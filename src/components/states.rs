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
    Direct,
    Block,
    RoomPassword,
    RoomOptions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub name: String,
    pub hash: String,
    pub public: bool,
    /// Two-user chat (not a group room)
    pub direct: bool,
    /// Unread counter from the server
    pub unread: u32,
    /// creator-only options, loaded on demand
    pub options: Option<RoomOptions>,
    /// join password typed by this client (never listed from the server)
    pub password: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomOptions {
    pub is_owner: bool,
    pub show_history: bool,
    pub show_members: bool,
    pub has_password: bool,
    pub member_names: Vec<String>,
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
            !c.is_control() && !matches!(*c,'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .collect()
}
