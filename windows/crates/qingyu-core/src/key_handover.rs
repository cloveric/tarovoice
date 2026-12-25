use std::future::Future;
use std::time::Duration;

use thiserror::Error;

use crate::cloud_client::{CloudClient, CloudFailure};
use crate::sync_engine::CloudSession;
use crate::sync_keys::{from_base64_url, seal_for, AccountKey, KeyRequest, SyncError};

/// How far a new device is with getting the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asking {
    Waiting,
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

/// Asks for the key, and waits for a day at most until another device of the owner is awake. `None`: it took too long, or
/// somebody ended it. `pause`: between two questions at first. `nap`: waits so long, or less if somebody may have a key now;
/// `true` if the owner is watching.
pub async fn ask_for_key<F: Future<Output = bool>>(
    client: &CloudClient,
    (account_id, device_id, token): (&str, &str, &str),
    pause: Duration,
    mut nap: impl FnMut(Duration) -> F,
    mut show: impl FnMut(Asking),
) -> Result<Option<AccountKey>, KeyTrouble> {
    let request = KeyRequest::new(account_id, device_id);
    let short = pause * 5 / 2;
    let mut wait = short;
    while let Err(failure) = client.request_key(&request.public_key(), token).await {
        if failure.code == "no_key" {
            show(Asking::NobodyHasOne);
        } else if !may_pass(&failure) {
            return Err(failure.into());
        }
        wait = if nap(wait).await { short } else { (wait * 6 / 5).min(Duration::from_secs(60)) };
    }
    show(Asking::Waiting);
    let mut wait = pause;
    loop {
        wait = if nap(wait).await { pause } else { (wait * 21 / 20).min(Duration::from_secs(20)) };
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
    }
}

impl CloudSession {
    /// Hands the key to the owner's new devices that wait for it: whoever has signed in is let in. Gives their names.
    pub async fn let_others_in(&self, account_id: &str) -> Result<Vec<String>, CloudFailure> {
        let mut names = Vec::new();
        for one in self.client.waiting(&self.token).await? {
            let sealed = from_base64_url(&one.public_key).and_then(|public_key| seal_for(account_id, &one.device_id, &public_key, &self.key).ok());
            let Some(sealed) = sealed else { continue };
            match self.client.give_key(&one, &sealed, &self.token).await {
                // Another device was faster, or the new one has gone.
                Err(failure) if failure.code == "no_request" => {}
                given => {
                    given?;
                    names.push(one.name);
                }
            }
        }
        Ok(names)
    }
}
