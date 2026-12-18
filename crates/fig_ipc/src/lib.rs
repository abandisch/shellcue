pub mod local;

mod error;

mod buffered_reader;
mod peer;
mod recv_message;
mod send_message;
mod send_recv_message;
mod unix_socket;

pub use buffered_reader::BufferedReader;
pub use error::{
    ConnectError,
    Error,
    RecvError,
    SendError,
};
pub use peer::{
    check_desktop_peer,
    check_peer,
    check_peer_or_unreadable,
};
pub use recv_message::RecvMessage;
pub use send_message::SendMessage;
pub use send_recv_message::SendRecvMessage;
pub use unix_socket::{
    BufferedUnixStream,
    bind_socket,
    prepare_socket_dir,
    socket_connect,
    socket_connect_timeout,
    validate_socket,
};
