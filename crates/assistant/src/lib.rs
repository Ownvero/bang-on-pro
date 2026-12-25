//! # filmcraft-assistant
//!
//! Lets the user's own AI app edit the open project. The app is the vendor's unmodified command-line
//! program, signed in by the user with their own plan: nothing here reads, copies or stores a login,
//! and API keys in the environment are not passed on, so a request is never billed to one by surprise.
//!
//! One request goes like this: [`Server`] opens a loopback port with a token of its own; [`Run`]
//! starts the AI app in an empty folder with every built-in tool off and one MCP server, which is this
//! same program started again with [`TOOLS_ARG`]; that forwards each tool call to the port
//! ([`serve_tools`]), and the editor answers it on its main thread. When the request ends the port is
//! gone. An app that reaches for anything but the editor's tools is stopped ([`Event::Strayed`]).

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

mod chat;
mod design;
mod opencode;
mod provider;
mod run;
mod server;
mod stock;
mod studio;
mod talk;
mod tools;

pub use chat::{Changed, Chat, Choice, Decided, Entry, Graphic, Making, Offer, Pick, Proposal, SoundOffer, Suggested};
pub use design::Design;
pub use provider::{Ai, Model, Provider, Status};
pub use run::{Event, Run};
pub use server::{Server, ToolRequest, tool_list, tool_reply};
pub use stock::{Picture, Preview};
pub use studio::{GraphicsStatus, NODE_DOWNLOAD_URL, graphics_status, install_hyperframes};
pub use talk::Mode;
pub use tools::serve_tools;

/// The argument this program is started with to serve the editor's tools on stdio.
pub const TOOLS_ARG: &str = "--assistant-tools";
/// The MCP server's name in the AI apps' configuration.
pub(crate) const SERVER: &str = "editor";
pub(crate) const ADDR_VAR: &str = "BANG_ON_TOOLS_ADDR";
pub(crate) const TOKEN_VAR: &str = "BANG_ON_TOOLS_TOKEN";
