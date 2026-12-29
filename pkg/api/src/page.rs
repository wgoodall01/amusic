use crate::db::AppReadTxn;
use crate::error::{Error, Result};
use derepo::{ListBuilder, Model, QueryError};
use serde::{Deserialize, Serialize};
use std::fmt::Display;
use std::str::FromStr;
use utoipa::{IntoParams, ToSchema};

/// Which page of a list to get. Lists are newest first, except for what's in a library, which is in
/// alphabetical order.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PageRef {
    /// How many records to get, at most.
    #[serde(default = "default_limit")]
    #[param(default = 50, minimum = 1, maximum = 200)]
    pub limit: usize,
    /// The `next_cursor` of the page before. Without it, or if it's empty, this is the first page.
    pub cursor: Option<String>,
}

const BAD_CURSOR: Error = Error::Invalid("cursor has to be the next_cursor of a page");

fn default_limit() -> usize {
    50
}

impl PageRef {
    /// A page of a list that isn't in a database. It has to be in order already, newest first.
    pub fn of<T, I: Ord + FromStr + Display>(
        self,
        mut all: Vec<T>,
        id: impl Fn(&T) -> I,
    ) -> Result<Paged<T>> {
        self.check()?;
        if let Some(cursor) = self.cursor() {
            let cursor: I = cursor.parse().map_err(|_| BAD_CURSOR)?;
            all.retain(|record| id(record) < cursor);
        }
        let more = all.len() > self.limit;
        all.truncate(self.limit);
        Ok(Paged {
            next_cursor: all.last().filter(|_| more).map(|last| id(last).to_string()),
            records: all,
        })
    }

    /// A page of a list that isn't in order yet. The key has to be different for each record.
    pub fn sorted<T>(self, all: Vec<T>, key: impl Fn(&T) -> String) -> Result<Paged<T>> {
        self.check()?;
        let mut all: Vec<_> = all
            .into_iter()
            .map(|record| (key(&record), record))
            .collect();
        if let Some(cursor) = self.cursor() {
            all.retain(|(key, _)| *key > cursor);
        }
        all.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        let more = all.len() > self.limit;
        all.truncate(self.limit);
        Ok(Paged {
            next_cursor: all.last().filter(|_| more).map(|(key, _)| key.clone()),
            records: all.into_iter().map(|(_, record)| record).collect(),
        })
    }

    pub async fn get<T: Model + Send + 'static>(
        self,
        mut list: ListBuilder<T>,
        txn: &AppReadTxn,
    ) -> Result<Paged<T>> {
        self.check()?;
        if let Some(cursor) = self.cursor() {
            list = list.after(cursor);
        }
        let page = list.page_size(self.limit).execute(txn).await;
        let page = page.map_err(|error| match error {
            // derepo has no error of its own for this
            QueryError::Deserialize(e) if e.starts_with("invalid cursor") => BAD_CURSOR,
            error => error.into(),
        })?;
        Ok(Paged {
            records: page.records,
            next_cursor: page.next_cursor,
        })
    }

    fn cursor(&self) -> Option<String> {
        self.cursor.clone().filter(|cursor| !cursor.is_empty())
    }

    fn check(&self) -> Result<()> {
        if (1..=200).contains(&self.limit) {
            Ok(())
        } else {
            Err(Error::Invalid("limit has to be from 1 to 200"))
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Paged<T> {
    pub records: Vec<T>,
    /// Null on the last page.
    #[schema(required)]
    pub next_cursor: Option<String>,
}
