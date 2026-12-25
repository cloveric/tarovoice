use std::collections::HashMap;
use std::future::Future;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use thiserror::Error;

use crate::cloud_client::{CloudClient, CloudFailure};
use crate::sync_engine::CloudSession;
use crate::sync_keys::{from_base64_url, AccountKey, KeyGrant, KeyRequest, ShownKey, SyncError};

/// How far a new device is with getting the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asking {
    Waiting,
    /// The owner compares them with the ones on the device that has the key, and agrees there. `on`: its name.
    Digits { digits: String, on: Option<String> },
    /// No phone has made the key yet.
    NobodyHasOne,
}

/// Why there is no key.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum KeyTrouble {
    #[error(transparent)]
    Cloud(#[from] CloudFailure),
    /// The other side is not what it says it is, or a newer version.
    #[error(transparent)]
    Sync(#[from] SyncError),
}

/// Whether the same question may get another answer a little later.
fn may_pass(failure: &CloudFailure) -> bool {
    matches!(failure.status, 0 | 429 | 500..)
}

/// Asks the owner's other devices for the key, and waits for ten minutes at most. `None`: it took too long, or somebody
/// ended it. `pause`: between two questions. `nap`: waits until somebody may have a key; `true` if the owner is watching.
pub async fn ask_for_key<F: Future<Output = bool>>(
    client: &CloudClient,
    (account_id, device_id, token): (&str, &str, &str),
    pause: Duration,
    mut nap: impl FnMut(Duration) -> F,
    mut show: impl FnMut(Asking),
) -> Result<Option<AccountKey>, KeyTrouble> {
    let mut request = KeyRequest::new(account_id, device_id);
    let short = pause * 5 / 2;
    let mut wait = short;
    while let Err(failure) = client.request_key(&request.commitment(), token).await {
        if failure.code == "no_key" {
            show(Asking::NobodyHasOne);
        } else if !may_pass(&failure) {
            return Err(failure.into());
        }
        wait = if nap(wait).await { short } else { (wait * 6 / 5).min(Duration::from_secs(60)) };
    }
    show(Asking::Waiting);
    let (mut shown, mut arrived): (Option<ShownKey>, bool) = (None, false);
    loop {
        tokio::time::sleep(pause).await;
        let answer = match client.key_answer(token).await {
            Ok(Some(answer)) => answer,
            Ok(None) => return Ok(None),
            Err(failure) if may_pass(&failure) => continue,
            Err(failure) => return Err(failure.into()),
        };
        if let Some(sealed) = answer.sealed {
            let key = request.receive(&from_base64_url(&sealed).ok_or(SyncError::UnknownFormat)?)?;
            if answer.key_id.as_deref() != Some(key.id()) {
                return Err(SyncError::NotTheDevice.into());
            }
            let _ = client.end_key_request(token).await;
            return Ok(Some(key));
        }
        if let (None, Some(number)) = (&shown, answer.answer) {
            let (own, digits) = request.reveal(&from_base64_url(&number).ok_or(SyncError::UnknownFormat)?)?;
            shown = Some(own);
            show(Asking::Digits { digits, on: answer.by });
        }
        if let Some(own) = shown.as_ref().filter(|_| !arrived) {
            match client.reveal(own, token).await {
                // `no_request`: an earlier try arrived after all, or the next answer says that it is over.
                Err(failure) if failure.code != "no_request" && !may_pass(&failure) => return Err(failure.into()),
                Err(failure) if failure.code != "no_request" => {}
                _ => arrived = true,
            }
        }
    }
}

/// A new device that shows the same digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visitor {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub digits: String,
}

struct Promise {
    commitment: String,
    grant: KeyGrant,
    shown: Option<ShownKey>,
}

/// On a device that has the key: lets the owner's new devices in.
pub struct KeyGiver {
    session: CloudSession,
    account_id: String,
    promises: Mutex<HashMap<String, Promise>>,
}

impl KeyGiver {
    pub fn new(session: CloudSession, account_id: &str) -> Self {
        Self { session, account_id: account_id.into(), promises: Mutex::default() }
    }

    fn promises(&self) -> std::sync::MutexGuard<'_, HashMap<String, Promise>> {
        self.promises.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Answers who has just come, and tells who can be compared with now.
    /// `true`: nobody waits for this device any more, so there is no need to look again before the server says so.
    pub async fn look(&self) -> Result<(Vec<Visitor>, bool), CloudFailure> {
        let (client, token) = (&self.session.client, &self.session.token);
        let (mut visitors, mut done) = (Vec::new(), true);
        for one in client.waiting(token).await? {
            if one.answered == "no" {
                let Some(commitment) = from_base64_url(&one.commitment) else { continue };
                let grant = KeyGrant::new(&self.account_id, &one.device_id, &commitment);
                match client.answer(&grant, &one.device_id, token).await {
                    // Another device was faster, or the new one has gone.
                    Err(failure) if failure.code == "no_request" => continue,
                    answered => answered?,
                }
                self.promises().insert(one.device_id, Promise { commitment: one.commitment, grant, shown: None });
                done = false;
            } else if one.answered == "here" {
                let mut promises = self.promises();
                let Some(promise) = promises.get_mut(&one.device_id).filter(|own| own.commitment == one.commitment) else { continue };
                done = false;
                // It shows something else than it promised: nobody is asked about such a device.
                let Some((shown, digits)) = one.shown().and_then(|shown| promise.grant.digits(&shown).ok().map(|digits| (shown, digits))) else { continue };
                promise.shown = Some(shown);
                visitors.push(Visitor { id: one.device_id, name: one.name, platform: one.platform, digits });
            }
        }
        Ok((visitors, done))
    }

    /// The owner saw the same digits on both.
    pub async fn allow(&self, id: &str) -> Result<(), KeyTrouble> {
        let sealed = {
            let promises = self.promises();
            let promise = promises.get(id).ok_or(SyncError::NotTheDevice)?;
            promise.grant.seal(&self.session.key, promise.shown.as_ref().ok_or(SyncError::NotTheDevice)?)?
        };
        self.session.client.approve(&sealed, id, &self.session.token).await?;
        self.promises().remove(id);
        Ok(())
    }

    /// Somebody else has signed in with the owner's account.
    pub async fn refuse(&self, id: &str) -> Result<(), CloudFailure> {
        self.session.client.remove_device(id, &self.session.token).await?;
        self.promises().remove(id);
        Ok(())
    }
}
