//! Dataset inspector state, views, details, labels, and pane job workflows.

use super::*;

pub(super) mod data_toolkit;
pub(super) mod details;
pub(super) mod jobs;
pub(super) mod labels;
pub(super) mod presentation;
pub(super) mod table_reads;
pub(super) mod views;

pub(super) use labels::*;
pub(super) use views::*;
