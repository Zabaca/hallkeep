//! What the API is handed to connect an app with (ticket 33e).

use std::pin::Pin;

use hallkeep_core::provisioning::{AppSetup, Connection, Stopped, Untried};
use time::OffsetDateTime;

use crate::{App, Fault, Sends, Token};

pub struct Setup<S> {
    pub sends: S,
}

fn app(is: &Connection, token: &str) -> Result<App, Untried> {
    let token = Token::new(token).map_err(|_| Untried::Token)?;
    let app = App::new(&is.address, token, is.ways.clone(), is.closing, false);
    app.map_err(|_| Untried::Address)
}

impl<S: Sends + Send + Sync> AppSetup for Setup<S> {
    fn fits(&self, connection: &Connection) -> bool {
        app(connection, "any").is_ok()
    }

    fn try_out<'a>(
        &'a self,
        connection: &'a Connection,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), Untried>> + Send + 'a>> {
        Box::pin(async move {
            let app = app(connection, token)?;
            let tried = app.check(&self.sends, OffsetDateTime::now_utc()).await;
            tried.map_err(untried)
        })
    }
}

fn untried(fault: Fault) -> Untried {
    match fault {
        Fault::UnfitAddress => Untried::Stops(Stopped::AddressRefused),
        Fault::TokenRefused | Fault::UnfitToken => Untried::Stops(Stopped::TokenRefused),
        Fault::NotAllowed => Untried::Stops(Stopped::NotAllowed),
        Fault::Redirect => Untried::Stops(Stopped::Redirect),
        Fault::Busy { .. } => Untried::Busy,
        Fault::NoAnswer => Untried::Silent,
        // Whatever else an app says to a question for one account is no answer of this protocol.
        _ => Untried::Stops(Stopped::NotScim),
    }
}
