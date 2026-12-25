use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use qingyu_core::{
    ask_for_key, from_base64_url, to_base64_url, AccountKey, Asking, CloudClient, CloudFailure, CloudMember, CloudNews, CloudSession, KeyGiver,
    KeyTrouble, LexiconStore, SharedClip, SignInProvider, SyncDevice, SyncEngine, SyncError, SyncHalt, SyncOutcome, SyncPlatform, Visitor,
    WebSignIn, WebSignInFailure,
};
use qingyu_platform::{computer_name, Clipboard, ClipboardWatch, MemberVault};
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::browser;

const SERVER: &str = "https://tarovoice.896686.xyz";
const MARKER_FILE: &str = "member";
/// The page says that it is on the screen each time it is drawn.
const PAGE_IS_OPEN: Duration = Duration::from_secs(10);
/// What this computer needs to stay signed in.
#[derive(Clone, Serialize, Deserialize)]
pub struct MemberLogin {
    pub token: String,
    pub account_id: String,
    pub device_id: String,
    pub provider: SignInProvider,
    /// `None` until another device or the recovery code gave it. Without it the membership shows, and nothing is shared.
    pub key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MemberPhase {
    #[default]
    SignedOut,
    SigningIn,
    SignedIn,
}

/// How far this computer is with getting the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyStep {
    Idle,
    Asking,
    /// The owner compares them with the ones on the device that has the key. `on`: its name.
    Digits { digits: String, on: Option<String> },
    /// 清语 was never opened with this account on a phone.
    NobodyHasOne,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryCheck {
    Checking,
    WrongCode,
    Offline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberProblem {
    Offline,
    /// The other side is not what it says it is, or a newer version.
    Outdated,
    SignInFailed,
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
    pub provider: Option<SignInProvider>,
    /// `None`: this computer has the key.
    pub key_step: Option<KeyStep>,
    /// What came of the recovery code that was typed.
    pub recovery: Option<RecoveryCheck>,
    pub member: Option<CloudMember>,
    pub problem: Option<MemberProblem>,
    pub syncing: bool,
    pub last_sync: Option<DateTime<Utc>>,
    pub clips: Vec<SharedClip>,
    /// So many words are gone here that the owner has to say whether they shall go everywhere.
    pub deleted_words: Option<usize>,
    /// A new device that shows the same digits as this computer.
    pub visitor: Option<Visitor>,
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

/// From signing in, or getting the key, to signing out.
struct Session {
    login: MemberLogin,
    client: CloudClient,
    shared: Option<Shared>,
    turn: Mutex<Turn>,
}

/// What the key opens.
struct Shared {
    cloud: CloudSession,
    engine: tokio::sync::Mutex<SyncEngine>,
    giver: KeyGiver,
}

#[derive(Default)]
struct State {
    view: Arc<MemberView>,
    session: Option<Arc<Session>>,
    /// Counts the attempts to sign in, so that one that was cancelled does not succeed any more.
    attempt: u64,
    signing_in: Option<JoinHandle<()>>,
    /// Right after signing in nobody has to press anything more on this computer.
    asks_by_itself: bool,
    asking: Option<JoinHandle<()>>,
    listening: Option<JoinHandle<()>>,
    waiting: Option<JoinHandle<()>>,
    looking: Option<JoinHandle<()>>,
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
    /// The phone is more likely to be in the owner's hand, so it may answer first.
    politeness: Duration,
    state: Mutex<State>,
    /// A membership that just began ends the pause before the server is asked again.
    began: Notify,
    page_seen: Mutex<Option<Instant>>,
    page_opened: Notify,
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
        Self::with_pause(store, runtime, server, vault, clipboard, wake, Duration::from_secs(2))
    }

    fn with_pause(
        store: Arc<Mutex<LexiconStore>>,
        runtime: Handle,
        server: Option<String>,
        vault: MemberVault,
        clipboard: Option<Arc<dyn Clipboard>>,
        wake: impl Fn() + Send + Sync + 'static,
        pause: Duration,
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
            pause,
            politeness: pause * 15 / 2,
            state: Mutex::default(),
            began: Notify::new(),
            page_seen: Mutex::default(),
            page_opened: Notify::new(),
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

    // MARK: Signing in and out

    /// `open` shows a page in the browser of the system. It gets a secret, so nobody writes the address down.
    pub fn sign_in(&self, provider: SignInProvider, open: impl FnOnce(&str) -> Result<(), String>) {
        let inner = &self.0;
        if inner.session().is_some() {
            return;
        }
        // Without the lock: opening the browser can take a moment.
        let begun = inner.client().ok_or(MemberProblem::Offline).and_then(|client| {
            let failed = |_| MemberProblem::SignInFailed;
            let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(failed)?;
            listener.set_nonblocking(true).map_err(failed)?;
            let port = listener.local_addr().map_err(failed)?.port();
            let web = WebSignIn::new(provider, format!("http://127.0.0.1:{port}/signed-in"));
            open(&client.sign_in_page(&web)).map_err(|_| MemberProblem::SignInFailed)?;
            Ok((listener, web))
        });
        let mut state = lock(&inner.state);
        let (listener, web) = match begun {
            Ok(begun) => begun,
            Err(problem) => return Arc::make_mut(&mut state.view).problem = Some(problem),
        };
        state.attempt += 1;
        state.view = Arc::new(MemberView { phase: MemberPhase::SigningIn, ..MemberView::default() });
        let task = inner.runtime.spawn(inner.clone().wait_for_browser(state.attempt, listener, web));
        if let Some(before) = state.signing_in.replace(task) {
            before.abort();
        }
    }

    pub fn cancel_sign_in(&self) {
        let mut state = lock(&self.0.state);
        state.attempt += 1;
        if let Some(task) = state.signing_in.take() {
            task.abort();
        }
        if state.session.is_none() {
            state.view = Arc::default();
        }
    }

    // MARK: Getting the key

    /// Asks the owner's other devices, and waits for ten minutes at most.
    pub fn ask_for_key(&self) {
        if let Some(session) = self.0.session() {
            self.0.ask_for_key(&session);
        }
    }

    pub fn use_recovery_code(&self, code: &str) {
        let Some(session) = self.0.session().filter(|session| session.shared.is_none()) else { return };
        let (inner, code) = (self.0.clone(), code.to_string());
        inner.update(|view| view.recovery = Some(RecoveryCheck::Checking));
        self.0.runtime.spawn(async move {
            let key = match session.client.recovery(&session.login.token).await {
                Ok(wrapped) => AccountKey::unwrapped(&wrapped, &code).map_err(|_| RecoveryCheck::WrongCode),
                Err(failure) if failure.status == 401 => return inner.show(&session, failure),
                Err(_) => Err(RecoveryCheck::Offline),
            };
            match key {
                Ok(key) => {
                    let _ = session.client.end_key_request(&session.login.token).await;
                    inner.use_key(&session, Some(&key));
                }
                Err(failure) => inner.update_in(&session, |view| view.recovery = Some(failure)),
            }
        });
    }

    /// Another device shows the same digits, or it is not the owner's.
    pub fn answer_visitor(&self, visitor: &Visitor, allow: bool) {
        let Some(session) = self.0.session() else { return };
        let (inner, id) = (self.0.clone(), visitor.id.clone());
        self.0.update(|view| view.visitor = None);
        self.0.runtime.spawn(async move {
            let Some(shared) = &session.shared else { return };
            let answered = if allow { shared.giver.allow(&id).await } else { shared.giver.refuse(&id).await.map_err(Into::into) };
            match answered {
                Err(KeyTrouble::Cloud(failure)) => inner.failed(&session, failure).await,
                Err(KeyTrouble::Sync(error)) => inner.update_in(&session, |view| view.problem = Some(error.into())),
                Ok(()) => {}
            }
            inner.refresh(&session).await;
        });
    }

    /// The page is on the screen.
    pub fn page_is_open(&self) {
        let before = lock(&self.0.page_seen).replace(Instant::now());
        if before.is_none_or(|before| before.elapsed() > PAGE_IS_OPEN) {
            self.0.page_opened.notify_one();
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
            if let Err(failure) = session.client.remove_device(&id, &session.login.token).await {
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
            let Some(shared) = &session.shared else { return };
            if let Err(failure) = shared.cloud.remove(&id).await {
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

    // MARK: Signing in and out

    async fn wait_for_browser(self: Arc<Self>, attempt: u64, listener: TcpListener, web: WebSignIn) {
        let answer = async {
            let listener = tokio::net::TcpListener::from_std(listener).ok()?;
            tokio::time::timeout(Duration::from_secs(300), browser::answer(listener, &web)).await.ok()
        };
        match answer.await {
            Some((Ok(code), browser)) => {
                // Cancelling does not stop this part, so that no login is left behind on the server.
                let inner = self.clone();
                self.runtime.spawn(async move {
                    let signed_in = inner.finish(attempt, &web, &code).await;
                    browser.say(signed_in.is_ok()).await;
                    if let Err(problem) = signed_in {
                        inner.give_up(attempt, Some(problem));
                    }
                });
            }
            Some((Err(failure), browser)) => {
                self.give_up(attempt, (failure != WebSignInFailure::Cancelled).then_some(MemberProblem::SignInFailed));
                browser.say(false).await;
            }
            None => self.give_up(attempt, Some(MemberProblem::SignInFailed)),
        }
    }

    fn give_up(&self, attempt: u64, problem: Option<MemberProblem>) {
        let mut state = lock(&self.state);
        if state.attempt == attempt && state.session.is_none() {
            state.view = Arc::new(MemberView { problem, ..MemberView::default() });
            drop(state);
            (self.wake)();
        }
    }

    async fn finish(self: &Arc<Self>, attempt: u64, web: &WebSignIn, code: &str) -> Result<(), MemberProblem> {
        let client = self.client().ok_or(MemberProblem::Offline)?;
        let device = SyncDevice::new(&device_name(), SyncPlatform::Windows);
        let login = client.sign_in(web, code, &device).await.map_err(|failure| match failure.status {
            0 => MemberProblem::Offline,
            _ => MemberProblem::SignInFailed,
        })?;
        let login = MemberLogin {
            token: login.device_token,
            account_id: login.account_id,
            device_id: login.device_id,
            provider: web.provider,
            key: None,
        };
        self.begin(login, Some(attempt))
    }

    fn keep(&self, login: &MemberLogin) -> Result<(), MemberProblem> {
        let text = serde_json::to_string(login).expect("a login is plain JSON");
        self.vault.save(&text).and_then(|()| fs::write(&self.marker, []).map_err(|e| e.to_string())).map_err(|_| MemberProblem::NoCredentials)
    }

    /// `attempt`: signed in just now, so it has to be kept.
    fn begin(self: &Arc<Self>, login: MemberLogin, attempt: Option<u64>) -> Result<(), MemberProblem> {
        let session = self.new_session(login)?;
        let mut state = lock(&self.state);
        if state.session.is_some() || attempt.is_some_and(|attempt| attempt != state.attempt) {
            if attempt.is_some() {
                self.give_back(&session);
            }
            return Ok(());
        }
        if attempt.is_some() {
            if let Err(problem) = self.keep(&session.login) {
                self.give_back(&session);
                return Err(problem);
            }
            state.asks_by_itself = true;
        }
        state.view = Arc::new(MemberView { phase: MemberPhase::SignedIn, provider: Some(session.login.provider), ..MemberView::default() });
        self.follow(&mut state, session);
        drop(state);
        (self.wake)();
        Ok(())
    }

    fn new_session(&self, login: MemberLogin) -> Result<Arc<Session>, MemberProblem> {
        let client = self.client().ok_or(MemberProblem::Offline)?.clone();
        let shared = login.key.as_ref().map(|key| {
            let cloud = CloudSession {
                client: client.clone(),
                token: login.token.clone(),
                key: AccountKey::from_bytes(&from_base64_url(key).ok_or(MemberProblem::Outdated)?)?,
                device: device_name(),
            };
            let engine = tokio::sync::Mutex::new(SyncEngine::new(cloud.clone(), &login.account_id, self.store.clone()));
            let giver = KeyGiver::new(cloud.clone(), &login.account_id);
            Ok::<_, MemberProblem>(Shared { cloud, engine, giver })
        });
        let wishes = Wishes { all_clips: true, ..Wishes::default() };
        Ok(Arc::new(Session { shared: shared.transpose()?, login, client, turn: Mutex::new(Turn { wishes, ..Turn::default() }) }))
    }

    fn follow(self: &Arc<Self>, state: &mut State, session: Arc<Session>) {
        let view = Arc::make_mut(&mut state.view);
        (view.key_step, view.recovery) = (session.shared.is_none().then_some(KeyStep::Idle), None);
        state.session = Some(session.clone());
        let inner = self.clone();
        let listening = self.runtime.spawn(async move { inner.listen(&session).await });
        if let Some(before) = state.listening.replace(listening) {
            before.abort();
        }
    }

    /// Takes this computer off the owner's list of devices.
    fn give_back(&self, session: &Arc<Session>) {
        let session = session.clone();
        self.runtime.spawn(async move { session.client.remove_device(&session.login.device_id, &session.login.token).await });
    }

    // MARK: Getting the key

    fn ask_for_key(self: &Arc<Self>, session: &Arc<Session>) {
        let mut state = lock(&self.state);
        if session.shared.is_some() || !state.session.as_ref().is_some_and(|now| Arc::ptr_eq(now, session)) {
            return;
        }
        state.asks_by_itself = false;
        let view = Arc::make_mut(&mut state.view);
        (view.key_step, view.problem) = (Some(KeyStep::Asking), None);
        let (inner, session) = (self.clone(), session.clone());
        let asking = self.runtime.spawn(async move {
            match inner.wait_for_key(&session).await {
                Ok(Some(key)) => inner.use_key(&session, Some(&key)),
                Ok(None) => inner.update_in(&session, |view| view.key_step = Some(KeyStep::Idle)),
                Err(refused) => {
                    inner.update_in(&session, |view| view.key_step = Some(KeyStep::Idle));
                    match refused {
                        KeyTrouble::Cloud(failure) => inner.show(&session, failure),
                        KeyTrouble::Sync(error) => inner.update_in(&session, |view| view.problem = Some(error.into())),
                    }
                    let _ = session.client.end_key_request(&session.login.token).await;
                }
            }
        });
        if let Some(before) = state.asking.replace(asking) {
            before.abort();
        }
        drop(state);
        (self.wake)();
    }

    async fn wait_for_key(&self, session: &Arc<Session>) -> Result<Option<AccountKey>, KeyTrouble> {
        let login = &session.login;
        let nap = |pause| async move {
            let opened = tokio::time::timeout(pause, self.page_opened.notified()).await.is_ok();
            opened || lock(&self.page_seen).is_some_and(|seen| seen.elapsed() < PAGE_IS_OPEN)
        };
        let show = |asking| {
            let step = match asking {
                Asking::Waiting => KeyStep::Asking,
                Asking::Digits { digits, on } => KeyStep::Digits { digits, on },
                Asking::NobodyHasOne => KeyStep::NobodyHasOne,
            };
            self.update_in(session, |view| view.key_step = Some(step));
        };
        ask_for_key(&session.client, (&login.account_id, &login.device_id, &login.token), self.pause, nap, show).await
    }

    // MARK: Letting another device in

    /// Goes on until nobody waits any more: the other device needs a moment to show its digits.
    fn look(self: &Arc<Self>, session: &Arc<Session>) {
        let mut state = lock(&self.state);
        if session.shared.is_none() || state.looking.as_ref().is_some_and(|before| !before.is_finished()) {
            return;
        }
        let (inner, session) = (self.clone(), session.clone());
        state.looking = Some(self.runtime.spawn(async move {
            tokio::time::sleep(inner.politeness).await;
            for _ in 0..400 {
                let Some(shared) = session.shared.as_ref().filter(|_| inner.is_current(&session)) else { return };
                if let Ok((visitors, done)) = shared.giver.look().await {
                    let first = visitors.into_iter().next();
                    if lock(&inner.state).view.visitor != first {
                        inner.update_in(&session, |view| view.visitor = first);
                    }
                    if done {
                        return;
                    }
                }
                tokio::time::sleep(inner.pause * 3 / 4).await;
            }
        }));
    }

    /// `None`: the key is another one now, so what this computer knows of the server is worth nothing. The words are still here.
    fn use_key(self: &Arc<Self>, session: &Arc<Session>, key: Option<&AccountKey>) {
        let login = MemberLogin { key: key.map(|key| to_base64_url(key.bytes())), ..session.login.clone() };
        let mut state = lock(&self.state);
        if !state.session.as_ref().is_some_and(|now| Arc::ptr_eq(now, session)) {
            return;
        }
        for task in [state.asking.take(), state.waiting.take(), state.looking.take()].into_iter().flatten() {
            task.abort();
        }
        let kept = self.keep(&login);
        let new = self.new_session(login);
        let view = Arc::make_mut(&mut state.view);
        (view.clips, view.last_sync, view.deleted_words, view.syncing, view.problem, view.visitor) = (Vec::new(), None, None, false, None, None);
        match (key.is_none(), kept, new) {
            (false, Err(problem), _) | (_, _, Err(problem)) => {
                (view.key_step, view.recovery, view.problem) = (Some(KeyStep::Idle), None, Some(problem));
            }
            (forgets, _, Ok(new)) => {
                if forgets {
                    SyncEngine::forget(&self.data_directory);
                    state.asks_by_itself = true;
                }
                self.follow(&mut state, new);
            }
        }
        drop(state);
        self.watch_clipboard();
        (self.wake)();
    }

    fn stop(&self, state: &mut State) {
        state.attempt += 1;
        for task in [state.signing_in.take(), state.asking.take(), state.listening.take(), state.waiting.take(), state.looking.take()].into_iter().flatten() {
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
            (state.session, state.asks_by_itself) = (None, false);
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
                let listens = self.is_active() && session.shared.is_some();
                let events = if listens { session.client.events(&session.login.token).await.ok() } else { None };
                self.sync(session);
                if let Some(mut events) = events {
                    loop {
                        match tokio::time::timeout(Duration::from_secs(300), events.next()).await {
                            Ok(Some(CloudNews::Changed)) => self.sync(session),
                            Ok(Some(CloudNews::KeyRequest)) => self.look(session),
                            Ok(None) => break,
                            Err(_) => self.refresh(session).await,
                        }
                    }
                }
            }
            if opened.elapsed() >= Duration::from_secs(30) {
                pause = self.pause;
            }
            let began = tokio::time::timeout(pause, self.began.notified()).await.is_ok();
            pause = if began { self.pause } else { (pause * 2).min(Duration::from_secs(60)) };
        }
    }

    async fn refresh(self: &Arc<Self>, session: &Arc<Session>) {
        if self.reload(session).await {
            self.sync(session);
        }
    }

    /// Whether the server knows this computer. Never asks it more than once.
    async fn reload(self: &Arc<Self>, session: &Arc<Session>) -> bool {
        match session.client.member(&session.login.token).await {
            Ok(member) => {
                let ours = session.shared.as_ref().map(|shared| shared.cloud.key.id());
                if ours.is_some() && member.key_id.is_some() && ours != member.key_id.as_deref() {
                    self.use_key(session, None);
                    return false;
                }
                let active = member.membership.active;
                let mut began = false;
                self.update_in(session, |view| {
                    began = active && !view.is_active();
                    view.member = Some(member);
                });
                self.watch_clipboard();
                if began {
                    self.began.notify_one();
                }
                if active && lock(&self.state).asks_by_itself {
                    self.ask_for_key(session);
                }
                if active {
                    self.look(session);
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
        let Some(session) = state.session.clone().filter(|session| session.shared.is_some()) else { return };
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
        if session.shared.is_none() {
            return;
        }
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
        let Some(shared) = session.shared.as_ref().filter(|_| self.is_current(session)) else { return };
        let membership = lock(&self.state).view.member.as_ref().map(|member| (member.membership.active, member.membership.readable));
        // Without a membership the server would only refuse.
        let Some((active, true)) = membership else { return };
        let (lexicon, clipboard, take) = self.settings();
        let mut engine = shared.engine.lock().await;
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
            match shared.cloud.clips().await {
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
        } else if failure.code == "key_changed" {
            self.use_key(session, None);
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
        let shares = state.session.as_ref().is_some_and(|session| session.shared.is_some());
        if wanted && shares && state.view.is_active() { clipboard.start() } else { clipboard.stop() }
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
            let Some(shared) = &session.shared else { return };
            match shared.cloud.share(&text).await {
                Ok(clip) => inner.update_in(&session, |view| show_clips(view, None, SyncOutcome { clips: vec![clip], ..Default::default() })),
                Err(failure) => inner.failed(&session, failure).await,
            }
        });
    }
}

fn device_name() -> String {
    computer_name().unwrap_or_else(|| "Windows PC".into())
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

#[cfg(test)]
#[path = "member_tests.rs"]
mod tests;
