use crate::db::AppReadTxn;
use crate::error::{Error, Result};
use derepo::{ListBuilder, Model, QueryError};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// Which page of a list to get. Lists are newest first.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PageRef {
    /// How many records to get, at most.
    #[serde(default = "default_limit")]
    #[param(default = 50, minimum = 1, maximum = 200)]
    pub limit: usize,
    /// The `next_cursor` of the page before. Without it, this is the first page.
    pub cursor: Option<String>,
}

fn default_limit() -> usize {
    50
}

impl PageRef {
    pub async fn get<T: Model + Send + 'static>(
        self,
        mut list: ListBuilder<T>,
        txn: &AppReadTxn,
    ) -> Result<Paged<T>> {
        if !(1..=200).contains(&self.limit) {
            return Err(Error::Invalid("limit has to be from 1 to 200"));
        }
        if let Some(cursor) = self.cursor {
            list = list.after(cursor);
        }
        let page = list.page_size(self.limit).execute(txn).await;
        let page = page.map_err(|error| match error {
            // derepo has no error of its own for this
            QueryError::Deserialize(e) if e.starts_with("invalid cursor") => {
                Error::Invalid("cursor has to be the next_cursor of a page")
            }
            error => error.into(),
        })?;
        Ok(Paged {
            records: page.records,
            next_cursor: page.next_cursor,
        })
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Paged<T> {
    pub records: Vec<T>,
    /// Null on the last page.
    #[schema(required)]
    pub next_cursor: Option<String>,
}
