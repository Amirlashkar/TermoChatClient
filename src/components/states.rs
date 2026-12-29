#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    Main,
    Form,
    Confirm,
    Invite,
    Help,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    SignUp,
    Login,
    Create,
    Rename,
    Username,
    Password,
    Join,
    Find,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub name: String,
    pub hash: String,
    pub public: bool,
}

pub struct Message {
    pub time: String,
    pub author: String,
    pub body: String,
    pub mine: bool,
    pub attachment: Option<crate::server_talk::media::Item>,
}

pub fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .collect()
}
