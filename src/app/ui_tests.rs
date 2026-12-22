// Click-through tests: the whole interface runs in a 1440x900 window and
// receives real pointer moves, presses, releases and typed text at the
// on-screen position of each control (found by its name), then the result
// is checked. This is the same input path a mouse click takes.

use super::hubs::{DocFilter, OwnFilter, SheetsTab, TeamsPage};
use super::*;
use egui::Pos2;
use workboard_server::testing::temp_home;

mod ai;
mod apps;
mod archived;
mod audit_sweep;
mod ax_audit;
mod channel_order;
mod chat;
mod comments;
mod control;
mod crashes;
mod doc_comments;
mod doc_find;
mod doc_folders;
mod doc_unseen;
mod doc_versions;
mod docs;
mod empty_states;
mod file_preview;
mod forms;
mod goals;
mod harness;
mod hub_layout;
mod hub_sidebars;
mod huddle;
mod i18n_tests;
mod inbox;
mod ipad_touch;
mod layout_audit;
mod layout_audit_screens;
mod layout_tests;
mod live;
mod look;
mod mcp;
mod media;
mod meetings;
mod menubar;
mod mini;
mod narrow;
mod navigation;
mod notify_settings;
mod overlays;
mod people;
mod perf;
mod polls;
mod popout;
mod posts;
mod profile;
mod quick_add_key;
mod quit;
mod share_in;
mod sign_in;
mod slack;
mod tasks;
mod template_tests;
mod views;
mod voice;
mod wb_comments;
mod wb_erd;
mod wb_images;
mod web_links;
mod whiteboard;
mod wording_tests;
mod workspaces;

use harness::*;
// for the tests outside the click-through ones that look at painted shapes
pub(super) use harness::each_shape;
