use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use qingyu_core::{
    from_base64_url, to_base64_url, AccountKey, CloudClient, CloudFailure, CloudMember, CloudSession,
    LexiconStore, PairingClaim, PairingOffer, SharedClip, SyncDevice, SyncEngine, SyncError, SyncHalt, SyncOutcome, SyncPlatform,
};
use qingyu_platform::{computer_name, Clipboard, ClipboardWatch, MemberVault};
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

const SERVER: &str = "https://tarovoice.896686.xyz";
const MARKER_FILE: &str = "member";
/// A code is renewed this often, about an hour, before the page goes back to its button.
const CODES: usize = 6;

/// What this computer needs to stay signed in.
#[derive(Clone, Serialize, Deserialize)]
struct MemberLogin {
    token: String,
    account_id: String,
    device_id: String,
    key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MemberPhase {
    #[default]
    SignedOut,
    Pairing {
        code: String,
        link: String,
    },
    SignedIn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberProblem {
    Offline,
    /// The other side is not what it says it is, or a newer version.
    Outdated,
    SignedOutElsewhere,
    NoCredentials,
    Unreadable,
    NotSaved,
    Other(String),
}

impl From<CloudFailure> for MemberProblem {
    fn from(failure: CloudFailure) -> Self {
        if failure == CloudFailure::offline() || failure.status >= 500 { Self::Offline } else { Self::Other(failure.code) }
    }
}

impl From<SyncError> for MemberProblem {
    fn from(_: SyncError) -> Self {
        Self::Outdated
    }
}

/// What the page shows.
#[derive(Clone, Debug, Default)]
pub struct MemberView {
    pub phase: MemberPhase,
    pub member: Option<CloudMember>,
    pub problem: Option<MemberProblem>,
    pub syncing: bool,
    pub last_sync: Option<DateTime<Utc>>,
    pub clips: Vec<SharedClip>,
    /// So many words are gone here that the owner has to say whether they shall go everywhere.
    pub deleted_words: Option<usize>,
}

impl MemberView {
    pub fn is_active(&self) -> bool {
        self.member.as_ref().is_some_and(|member| member.membership.active)
    }
}

/// What the next sync does besides its usual work.
#[derive(Default)]
struct Wishes {
    read_again: bool,
    start_over: bool,
    deletions_are_meant: bool,
    all_clips: bool,
}

#[derive(Default)]
struct Turn {
    wishes: Wishes,
    syncing: bool,
    again: bool,
}

/// From signing in to signing out.
struct Session {
    login: MemberLogin,
    cloud: CloudSession,
    engine: tokio::sync::Mutex<SyncEngine>,
    turn: Mutex<Turn>,
}

#[derive(Default)]
struct State {
    view: Arc<MemberView>,
    session: Option<Arc<Session>>,
    /// Counts the attempts to sign in, so that one that was cancelled does not succeed any more.
    attempt: u64,
    pairing: Option<JoinHandle<()>>,
    listening: Option<JoinHandle<()>>,
    waiting: Option<JoinHandle<()>>,
}

struct Inner {
    store: Arc<Mutex<LexiconStore>>,
    runtime: Handle,
    server: Option<String>,
    client: OnceLock<Option<CloudClient>>,
    vault: MemberVault,
    clipboard: Option<ClipboardWatch>,
    marker: PathBuf,
    data_directory: PathBuf,
    wake: Box<dyn Fn() + Send + Sync>,
    /// Between two questions to the server.
    pause: Duration,
    state: Mutex<State>,
    /// A membership that just began ends the pause before the server is asked again.
    began: Notify,
}

/// The owner's 清语 account on this computer. A membership is bought in the phone version; here it is only used.
/// Dictation, the lexicon and everything else work without it.
pub struct MemberAccount(Arc<Inner>);

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl MemberAccount {
    /// Where 清语 Cloud answers.
    pub fn server() -> Option<String> {
        Some(std::env::var("QINGYU_CLOUD_URL").ok().filter(|url| !url.is_empty()).unwrap_or_else(|| SERVER.into()))
    }

    /// `wake`: something on the page changed, or words did.
    pub fn new(
        store: Arc<Mutex<LexiconStore>>,
        runtime: Handle,
        server: Option<String>,
        vault: MemberVault,
        clipboard: Option<Arc<dyn Clipboard>>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let data_directory = lock(&store).data_directory.clone();
        Self(Arc::new_cyclic(|inner: &Weak<Inner>| Inner {
            clipboard: clipboard.map(|clipboard| {
                let (store, inner) = (store.clone(), inner.clone());
                let skips = move |app: &str| lock(&store).settings.is_private_app(app);
                ClipboardWatch::new(clipboard, skips, move |text| {
                    if let Some(inner) = inner.upgrade() {
                        inner.share(text);
                    }
                })
            }),
            store,
            runtime,
            server,
            client: OnceLock::new(),
            vault,
            marker: data_directory.join(MARKER_FILE),
            data_directory,
            wake: Box::new(wake),
            pause: Duration::from_secs(2),
            state: Mutex::default(),
            began: Notify::new(),
        }))
    }

    pub fn view(&self) -> Arc<MemberView> {
        lock(&self.0.state).view.clone()
    }

    /// Asks the Credential Manager only on a computer that is signed in.
    pub fn start(&self) {
        if self.0.marker.exists() {
            let inner = self.0.clone();
            self.0.runtime.spawn_blocking(move || {
                let login = inner.vault.read().and_then(|login| serde_json::from_str(&login).ok());
                let begun = login.ok_or(MemberProblem::NoCredentials).and_then(|login| inner.begin(login, None));
                if let Err(problem) = begun {
                    inner.update(|view| view.problem = Some(problem));
                }
            });
        }
    }

    pub fn stop(&self) {
        self.0.stop(&mut lock(&self.0.state));
    }

    // MARK: Signing in

    pub fn sign_in(&self) {
        let mut state = lock(&self.0.state);
        if state.session.is_some() || self.0.server.is_none() {
            return;
        }
        state.attempt += 1;
        Arc::make_mut(&mut state.view).problem = None;
        let (inner, attempt) = (self.0.clone(), state.attempt);
        let task = self.0.runtime.spawn(async move {
            if let Err(problem) = inner.pair(attempt).await {
                let mut state = lock(&inner.state);
                if state.attempt == attempt {
                    let view = Arc::make_mut(&mut state.view);
                    (view.phase, view.problem) = (MemberPhase::SignedOut, problem);
                    drop(state);
                    (inner.wake)();
                }
            }
        });
        if let Some(before) = state.pairing.replace(task) {
            before.abort();
        }
    }

    pub fn cancel_sign_in(&self) {
        let mut state = lock(&self.0.state);
        state.attempt += 1;
        if let Some(pairing) = state.pairing.take() {
            pairing.abort();
        }
        if state.session.is_none() {
            Arc::make_mut(&mut state.view).phase = MemberPhase::SignedOut;
        }
    }

    /// The words stay on this computer.
    pub fn sign_out(&self) {
        if let Some(session) = self.0.session() {
            self.0.give_back(&session);
            self.0.leave(&session, None);
        }
    }

    pub fn remove_device(&self, id: &str) {
        let Some(session) = self.0.session() else { return };
        let (inner, id) = (self.0.clone(), id.to_string());
        self.0.runtime.spawn(async move {
            if let Err(failure) = session.cloud.client.remove_device(&id, &session.login.token).await {
                inner.failed(&session, failure).await;
            }
            inner.refresh(&session).await;
        });
    }

    // MARK: Staying the same

    pub fn refresh(&self) {
        if let Some(session) = self.0.session() {
            let inner = self.0.clone();
            self.0.runtime.spawn(async move { inner.refresh(&session).await });
        }
    }

    /// Words changed here. Waits a little, because often more than one does.
    pub fn sync_soon(&self) {
        self.0.sync_after(self.0.pause);
    }

    /// A switch on the page changed.
    pub fn settings_changed(&self) {
        let Some(session) = self.0.session() else { return };
        let (lexicon, clipboard, _) = self.0.settings();
        {
            let mut turn = lock(&session.turn);
            turn.wishes.read_again |= lexicon;
            turn.wishes.all_clips |= clipboard && self.view().clips.is_empty();
        }
        self.0.watch_clipboard();
        self.0.sync_after(Duration::ZERO);
    }

    pub fn answer_deleted_words(&self, delete_everywhere: bool) {
        let Some(session) = self.0.session() else { return };
        {
            let mut turn = lock(&session.turn);
            (turn.wishes.deletions_are_meant, turn.wishes.start_over) = (delete_everywhere, !delete_everywhere);
        }
        self.0.update(|view| view.deleted_words = None);
        self.0.sync_after(Duration::ZERO);
    }

    // MARK: Clipboard

    pub fn copy(&self, clip: &SharedClip) {
        self.0.put(clip.clone(), true);
    }

    pub fn remove(&self, clip: &SharedClip) {
        let Some(session) = self.0.session() else { return };
        let (inner, id) = (self.0.clone(), clip.id.clone());
        self.0.update(|view| view.clips.retain(|other| other.id != id));
        self.0.runtime.spawn(async move {
            if let Err(failure) = session.cloud.remove(&id).await {
                inner.failed(&session, failure).await;
            }
        });
    }

    /// For pictures and tests of the page.
    pub fn pose(&self, view: MemberView) {
        lock(&self.0.state).view = Arc::new(view);
    }
}

impl Drop for MemberAccount {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Inner {
    fn update(&self, change: impl FnOnce(&mut MemberView)) {
        change(Arc::make_mut(&mut lock(&self.state).view));
        (self.wake)();
    }

    /// Changes the page, unless the owner signed out meanwhile.
    fn update_in(&self, session: &Arc<Session>, change: impl FnOnce(&mut MemberView)) {
        let mut state = lock(&self.state);
        if state.session.as_ref().is_some_and(|now| Arc::ptr_eq(now, session)) {
            change(Arc::make_mut(&mut state.view));
            drop(state);
            (self.wake)();
        }
    }

    fn session(&self) -> Option<Arc<Session>> {
        lock(&self.state).session.clone()
    }

    fn is_current(&self, session: &Arc<Session>) -> bool {
        self.session().is_some_and(|now| Arc::ptr_eq(&now, session))
    }

    fn is_active(&self) -> bool {
        lock(&self.state).view.is_active()
    }

    /// `sync_lexicon`, `sync_clipboard`, `take_remote_clipboard`.
    fn settings(&self) -> (bool, bool, bool) {
        let settings = &lock(&self.store).settings;
        (settings.sync_lexicon, settings.sync_clipboard, settings.take_remote_clipboard)
    }

    fn client(&self) -> Option<&CloudClient> {
        self.client.get_or_init(|| CloudClient::new(self.server.as_deref()?)).as_ref()
    }

    // MARK: Signing in

    /// Shows codes until the phone takes one. `Err(None)`: nobody did.
    async fn pair(self: &Arc<Self>, attempt: u64) -> Result<(), Option<MemberProblem>> {
        let client = self.client().ok_or(MemberProblem::Offline)?;
        for _ in 0..CODES {
            let offer = PairingOffer::new(this_device());
            let open = client.start_pairing(&offer.request().map_err(MemberProblem::from)?).await.map_err(MemberProblem::from)?;
            {
                let mut state = lock(&self.state);
                if state.attempt != attempt {
                    return Ok(());
                }
                Arc::make_mut(&mut state.view).phase = MemberPhase::Pairing { code: offer.code.clone(), link: offer.link() };
            }
            (self.wake)();
            // The server says when the code is too old. The clock of this computer may be wrong.
            loop {
                tokio::time::sleep(self.pause).await;
                match client.claim(&open).await {
                    Ok(None) => {}
                    Ok(Some(claim)) => return self.finish(attempt, &offer, claim).map_err(Some),
                    Err(failure) if failure.status == 404 => break,
                    Err(failure) if MemberProblem::from(failure.clone()) == MemberProblem::Offline => {}
                    Err(failure) => return Err(Some(failure.into())),
                }
            }
        }
        Err(None)
    }

    fn finish(self: &Arc<Self>, attempt: u64, offer: &PairingOffer, claim: PairingClaim) -> Result<(), MemberProblem> {
        let sealed = from_base64_url(&claim.sealed).ok_or(MemberProblem::Outdated)?;
        let key = offer.receive(&sealed, &claim.account_id)?;
        let login = MemberLogin {
            token: claim.device_token,
            account_id: claim.account_id,
            device_id: claim.device_id,
            key: to_base64_url(key.bytes()),
        };
        self.begin(login, Some(attempt))
    }

    /// `attempt`: signed in just now, so it has to be kept.
    fn begin(self: &Arc<Self>, login: MemberLogin, attempt: Option<u64>) -> Result<(), MemberProblem> {
        let key = from_base64_url(&login.key).ok_or(MemberProblem::Outdated)?;
        let cloud = CloudSession {
            client: self.client().ok_or(MemberProblem::Offline)?.clone(),
            token: login.token.clone(),
            key: AccountKey::from_bytes(&key)?,
            device: this_device().name,
        };
        let engine = tokio::sync::Mutex::new(SyncEngine::new(cloud.clone(), &login.account_id, self.store.clone()));
        let wishes = Wishes { all_clips: true, ..Wishes::default() };
        let text = serde_json::to_string(&login).expect("a login is plain JSON");
        let session = Arc::new(Session { login, cloud, engine, turn: Mutex::new(Turn { wishes, ..Turn::default() }) });
        let mut state = lock(&self.state);
        if let Some(attempt) = attempt {
            if state.attempt != attempt {
                self.give_back(&session);
                return Ok(());
            }
            let kept = self.vault.save(&text).and_then(|()| fs::write(&self.marker, []).map_err(|e| e.to_string()));
            if kept.is_err() {
                self.give_back(&session);
                return Err(MemberProblem::NoCredentials);
            }
        }
        state.session = Some(session.clone());
        state.view = Arc::new(MemberView { phase: MemberPhase::SignedIn, ..MemberView::default() });
        let inner = self.clone();
        state.listening = Some(self.runtime.spawn(async move { inner.listen(&session).await }));
        drop(state);
        (self.wake)();
        Ok(())
    }

    /// Takes this computer off the owner's list of devices.
    fn give_back(&self, session: &Arc<Session>) {
        let session = session.clone();
        self.runtime.spawn(async move { session.cloud.client.remove_device(&session.login.device_id, &session.login.token).await });
    }

    fn stop(&self, state: &mut State) {
        state.attempt += 1;
        for task in [state.pairing.take(), state.listening.take(), state.waiting.take()].into_iter().flatten() {
            task.abort();
        }
        if let Some(clipboard) = &self.clipboard {
            clipboard.stop();
        }
    }

    fn leave(&self, session: &Arc<Session>, problem: Option<MemberProblem>) {
        {
            let mut state = lock(&self.state);
            if !state.session.as_ref().is_some_and(|now| Arc::ptr_eq(now, session)) {
                return;
            }
            self.stop(&mut state);
            self.vault.delete();
            let _ = fs::remove_file(&self.marker);
            SyncEngine::forget(&self.data_directory);
            state.session = None;
            state.view = Arc::new(MemberView { problem, ..MemberView::default() });
        }
        (self.wake)();
    }

    // MARK: Staying the same

    async fn listen(self: &Arc<Self>, session: &Arc<Session>) {
        let mut pause = self.pause;
        while self.is_current(session) {
            let opened = Instant::now();
            if self.reload(session).await {
                // The stream only says that something is new. Asking once it is open also covers what happened before.
                let events = if self.is_active() { session.cloud.client.events(&session.login.token).await.ok() } else { None };
                self.sync(session);
                if let Some(mut events) = events {
                    loop {
                        match tokio::time::timeout(Duration::from_secs(300), events.next()).await {
                            Ok(Some(())) => self.sync(session),
                            Ok(None) => break,
                            Err(_) => self.refresh(session).await,
                        }
                    }
                }
            }
            if opened.elapsed() >= Duration::from_secs(30) {
                pause = self.pause;
            }
            let _ = tokio::time::timeout(pause, self.began.notified()).await;
            pause = (pause * 2).min(Duration::from_secs(60));
        }
    }

    async fn refresh(self: &Arc<Self>, session: &Arc<Session>) {
        if self.reload(session).await {
            self.sync(session);
        }
    }

    /// Whether the server knows this computer. Never asks it more than once.
    async fn reload(self: &Arc<Self>, session: &Arc<Session>) -> bool {
        match session.cloud.client.member(&session.login.token).await {
            Ok(member) => {
                let mut began = false;
                self.update_in(session, |view| {
                    began = member.membership.active && !view.is_active();
                    view.member = Some(member);
                });
                self.watch_clipboard();
                if began {
                    self.began.notify_one();
                }
                true
            }
            Err(failure) => {
                self.show(session, failure);
                false
            }
        }
    }

    fn sync_after(self: &Arc<Self>, pause: Duration) {
        let mut state = lock(&self.state);
        let Some(session) = state.session.clone() else { return };
        let inner = self.clone();
        let waiting = self.runtime.spawn(async move {
            tokio::time::sleep(pause).await;
            inner.sync(&session);
        });
        if let Some(before) = state.waiting.replace(waiting) {
            before.abort();
        }
    }

    /// Runs on its own: neither the next change nor a new connection stops a sync halfway.
    fn sync(self: &Arc<Self>, session: &Arc<Session>) {
        {
            let mut turn = lock(&session.turn);
            turn.again = turn.syncing;
            if turn.syncing {
                return;
            }
            turn.syncing = true;
        }
        let (inner, session) = (self.clone(), session.clone());
        self.runtime.spawn(async move {
            inner.update_in(&session, |view| view.syncing = true);
            loop {
                inner.sync_once(&session).await;
                let mut turn = lock(&session.turn);
                turn.syncing = turn.again && inner.is_current(&session);
                turn.again = false;
                if !turn.syncing {
                    break;
                }
            }
            inner.update_in(&session, |view| view.syncing = false);
        });
    }

    async fn sync_once(self: &Arc<Self>, session: &Arc<Session>) {
        let membership = lock(&self.state).view.member.as_ref().map(|member| (member.membership.active, member.membership.readable));
        // Without a membership the server would only refuse.
        let Some((active, true)) = membership else { return };
        let (lexicon, clipboard, take) = self.settings();
        let mut engine = session.engine.lock().await;
        let wishes = std::mem::take(&mut lock(&session.turn).wishes);
        if wishes.start_over {
            engine.start_over();
        }
        if wishes.read_again {
            engine.read_again();
        }
        engine.deletions_are_meant |= wishes.deletions_are_meant;
        let mut outcome = engine.run(lexicon, active).await;
        drop(engine);
        let mut all = None;
        if clipboard && wishes.all_clips && outcome.is_ok() {
            match session.cloud.clips().await {
                Ok(clips) => all = Some(clips),
                Err(failure) => outcome = Err(failure.into()),
            }
        }
        match outcome {
            Ok(outcome) => {
                let arrived = outcome.clips.last().filter(|_| all.is_none() && clipboard && take && active).cloned();
                self.update_in(session, |view| {
                    if clipboard {
                        show_clips(view, all, outcome);
                    }
                    (view.last_sync, view.problem, view.deleted_words) = (Some(Utc::now()), None, None);
                });
                // Something from last night does not push away what is in the clipboard now.
                let fresh = arrived.filter(|clip| Utc::now() - clip.at < chrono::Duration::seconds(120));
                if let Some(clip) = fresh.filter(|_| self.is_current(session)) {
                    self.put(clip, false);
                }
            }
            Err(SyncHalt::ManyDeleted(count)) => self.update_in(session, |view| view.deleted_words = Some(count)),
            Err(halt) => {
                lock(&session.turn).wishes.all_clips |= wishes.all_clips;
                match halt {
                    SyncHalt::Cloud(failure) => self.failed(session, failure).await,
                    SyncHalt::Unreadable => self.update_in(session, |view| view.problem = Some(MemberProblem::Unreadable)),
                    _ => self.update_in(session, |view| view.problem = Some(MemberProblem::NotSaved)),
                }
            }
        }
    }

    async fn failed(self: &Arc<Self>, session: &Arc<Session>, failure: CloudFailure) {
        if failure.status == 402 {
            // No membership, or not any more. Syncing again now would only give the same answer.
            self.reload(session).await;
        } else {
            self.show(session, failure);
        }
    }

    fn show(&self, session: &Arc<Session>, failure: CloudFailure) {
        if failure.status == 401 {
            self.leave(session, Some(MemberProblem::SignedOutElsewhere));
        } else {
            self.update_in(session, |view| view.problem = Some(failure.into()));
        }
    }

    // MARK: Clipboard

    fn watch_clipboard(&self) {
        let wanted = self.settings().1;
        let mut state = lock(&self.state);
        if !wanted && !state.view.clips.is_empty() {
            Arc::make_mut(&mut state.view).clips.clear();
        }
        let Some(clipboard) = &self.clipboard else { return };
        if wanted && state.session.is_some() && state.view.is_active() { clipboard.start() } else { clipboard.stop() }
    }

    /// On a thread of its own, because another program may be slow to hand over the clipboard.
    fn put(&self, clip: SharedClip, clicked: bool) {
        if let Some(clipboard) = self.clipboard.clone() {
            self.runtime.spawn_blocking(move || clipboard.put(clip, clicked));
        }
    }

    fn share(self: &Arc<Self>, text: String) {
        let Some(session) = self.session().filter(|_| self.is_active() && self.settings().1) else { return };
        let inner = self.clone();
        self.runtime.spawn(async move {
            match session.cloud.share(&text).await {
                Ok(clip) => inner.update_in(&session, |view| show_clips(view, None, SyncOutcome { clips: vec![clip], ..Default::default() })),
                Err(failure) => inner.failed(&session, failure).await,
            }
        });
    }
}

/// Newest first. `all`: a fresh list instead of what is there.
fn show_clips(view: &mut MemberView, all: Option<Vec<SharedClip>>, outcome: SyncOutcome) {
    if let Some(all) = all {
        view.clips = all;
    } else {
        for clip in outcome.clips {
            view.clips.retain(|other| other.id != clip.id);
            view.clips.insert(0, clip);
        }
        view.clips.retain(|clip| !outcome.removed_clips.contains(&clip.id));
    }
    view.clips.truncate(50);
}

fn this_device() -> SyncDevice {
    SyncDevice::new(&computer_name().unwrap_or_else(|| "Windows PC".into()), SyncPlatform::Windows)
}
