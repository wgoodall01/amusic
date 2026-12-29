//! What a library says about itself: a single row, in the library.

use crate::context::Ctx;
use crate::db::{LibReadTxn, LibWriteTxn};
use crate::error::Result;
use crate::model::Library;
use derepo::{Model, save as save_row};
use serde::{Deserialize, Serialize};

const ONLY: i64 = 1;

#[derive(Serialize, Deserialize, Model)]
#[derepo(table = "library")]
struct Row {
    #[derepo(pk)]
    id: i64,
    #[serde(flatten)]
    library: Library,
}

/// None if the library is new, and `save` hasn't been called.
pub async fn get(txn: &LibReadTxn, _ctx: &Ctx) -> Result<Option<Library>> {
    Ok(Row::try_get(ONLY, txn).await?.map(|row| row.library))
}

pub async fn save(library: Library, txn: &LibWriteTxn<'_>, _ctx: &Ctx) -> Result<()> {
    Ok(save_row(&Row { id: ONLY, library }, txn).await?)
}
