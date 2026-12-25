use crate::auth::authenticate;
use crate::error::{ApiError, ApiResult};
use crate::http_server::AppState;
use crate::model::{Permission, PrincipalPermission};
use axum::middleware::from_fn_with_state;
use derepo::sqlite::Connection;
use derepo::{Filter, ListBuilder, Model, QueryError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

pub mod api_key;
pub mod auth;
pub mod me;
pub mod session;
pub mod system;
#[cfg(test)]
mod tests;
pub mod user;

/// Everything under /api. A handler listed here is in the OpenAPI spec too. Without a state, it's
/// only good for the spec.
pub fn router(state: Option<&AppState>) -> OpenApiRouter<AppState> {
    let needs_login = |mut router: OpenApiRouter<AppState>| {
        if let Some(state) = state {
            router = router.route_layer(from_fn_with_state(state.clone(), authenticate));
        }
        router
    };

    let auth_private = OpenApiRouter::new().routes(routes!(session::delete));
    let v1_private = OpenApiRouter::new()
        .routes(routes!(me::get))
        .routes(routes!(me::set_password))
        .routes(routes!(user::search))
        .routes(routes!(user::create))
        .routes(routes!(user::get, user::update, user::delete))
        .routes(routes!(api_key::search))
        .routes(routes!(api_key::create))
        .routes(routes!(api_key::get, api_key::update, api_key::delete));

    // Anyone can use these. They say `security(())`, which shows in the spec.
    let auth_public = OpenApiRouter::new()
        .routes(routes!(auth::metadata))
        .routes(routes!(auth::first_time_setup))
        .routes(routes!(session::create));
    let v1_public = OpenApiRouter::new()
        .routes(routes!(system::health))
        .routes(routes!(system::version));

    OpenApiRouter::new()
        .nest("/auth", auth_public.merge(needs_login(auth_private)))
        .nest("/v1", v1_public.merge(needs_login(v1_private)))
}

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
    async fn get<T: Model + Send + 'static>(
        self,
        mut list: ListBuilder<T>,
        db: &Connection,
    ) -> ApiResult<derepo::Page<T>> {
        if !(1..=200).contains(&self.limit) {
            return Err(ApiError::bad_request("limit has to be from 1 to 200"));
        }
        if let Some(cursor) = self.cursor {
            list = list.after(cursor);
        }
        let page = list.page_size(self.limit).execute(db).await;
        page.map_err(|error| match error {
            // derepo has no error of its own for this
            QueryError::Deserialize(e) if e.starts_with("invalid cursor") => {
                ApiError::bad_request("cursor has to be the next_cursor of a page")
            }
            error => error.into(),
        })
    }
}

/// `derepo::Page`, for the API.
#[derive(Debug, Serialize, ToSchema)]
pub struct Paged<T> {
    pub records: Vec<T>,
    /// Null on the last page.
    #[schema(required)]
    pub next_cursor: Option<String>,
}

/// What each of these users or API keys may do.
async fn permissions(
    principal: Vec<String>,
    db: &Connection,
) -> Result<HashMap<String, Permission>, QueryError> {
    #[derive(Filter)]
    #[derepo(for = "PrincipalPermission")]
    struct In {
        #[derepo(op = "in")]
        principal: Vec<String>,
    }
    let count = principal.len().max(1);
    let list = PrincipalPermission::list().filter(In { principal });
    let page = list.page_size(count).execute(db).await?;
    let pairs = page
        .records
        .into_iter()
        .map(|p| (p.principal, p.permission));
    Ok(pairs.collect())
}
