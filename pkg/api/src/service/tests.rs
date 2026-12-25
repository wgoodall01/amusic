use super::api_key::{self, CreateApiKey};
use super::user::{self, CreateUser, FirstTimeSetup, UpdateUser};
use crate::app::App;
use crate::context::{Ctx, Permission, Principal};
use crate::error::Error;
use crate::model::{ApiKeyId, PermissionSet, UserId};
use crate::page::PageRef;
use crate::repo;

const NONE: PermissionSet = PermissionSet {
    admin: false,
    read: false,
    write: false,
    play: false,
};
const READ: PermissionSet = PermissionSet { read: true, ..NONE };

fn bob(permission: PermissionSet) -> CreateUser {
    CreateUser {
        name: "Bob".into(),
        email: "bob@example.com".into(),
        password: "correct horse".into(),
        permission,
    }
}

fn first_page() -> PageRef {
    PageRef {
        limit: 50,
        cursor: None,
    }
}

macro_rules! fails {
    ($error:pat, $($result:expr),+ $(,)?) => {$(
        let result = $result.await;
        assert!(matches!(result, Err($error)), "{:?}", result.err());
    )+};
}

#[tokio::test]
async fn permissions_are_checked() {
    use Permission::*;
    let (app, _dir) = App::test().await;
    let user = Principal::User(UserId::new());

    let ctx = Ctx::test_as(&app, user, READ);
    assert!(ctx.has_permission(&[]).await);
    assert!(ctx.has_permission(&[Read]).await);
    assert!(!ctx.has_permission(&[Read, Write]).await);
    assert!(ctx.require_permission(&[Read]).await.is_ok());
    // It says which one is missing
    fails!(
        Error::Forbidden(Write),
        ctx.require_permission(&[Read, Write])
    );

    // Admin implies the rest, even if a row in the database doesn't say so
    let ctx = Ctx::test_as(
        &app,
        user,
        PermissionSet {
            admin: true,
            ..NONE
        },
    );
    assert!(ctx.has_permission(&[Admin, Read, Write, Play]).await);
}

#[tokio::test]
async fn only_admins_manage_users() {
    let (app, _dir) = App::test().await;
    let bob_id = user::create(bob(READ), &Ctx::test(&app))
        .await
        .unwrap()
        .user
        .id;
    let everything_else = PermissionSet {
        admin: false,
        ..PermissionSet::ADMIN
    };
    // Not even themselves
    let ctx = Ctx::test_as(&app, Principal::User(bob_id), everything_else);
    fails!(
        Error::Forbidden(Permission::Admin),
        user::search("".into(), first_page(), &ctx)
    );
    fails!(Error::Forbidden(Permission::Admin), user::get(bob_id, &ctx));
    fails!(
        Error::Forbidden(Permission::Admin),
        user::create(bob(READ), &ctx)
    );
    fails!(
        Error::Forbidden(Permission::Admin),
        user::update(bob_id, UpdateUser::default(), &ctx)
    );
    fails!(
        Error::Forbidden(Permission::Admin),
        user::delete(bob_id, &ctx)
    );
}

#[tokio::test]
async fn a_refused_change_leaves_nothing_behind() {
    let (app, _dir) = App::test().await;
    let ctx = Ctx::test(&app);
    let bob_id = user::create(bob(PermissionSet::ADMIN), &ctx)
        .await
        .unwrap()
        .user
        .id;
    let demote = || UpdateUser {
        name: Some("Robert".into()),
        permission: Some(NONE),
        ..Default::default()
    };
    fails!(
        Error::LastAdmin,
        user::update(bob_id, demote(), &ctx),
        user::delete(bob_id, &ctx)
    );
    fails!(Error::EmailTaken, user::create(bob(NONE), &ctx));

    let all = user::search("".into(), first_page(), &ctx)
        .await
        .unwrap()
        .records;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].user.name, "Bob");
    assert_eq!(all[0].permission, PermissionSet::ADMIN);
}

#[tokio::test]
async fn a_transaction_without_a_commit_is_undone() {
    let (app, _dir) = App::test().await;
    let ctx = Ctx::test(&app);
    let id = ApiKeyId::new();
    for commit in [false, true] {
        let txn = app.txn_app().await.unwrap();
        repo::permission::save(id, READ, &txn, &ctx).await.unwrap();
        if commit {
            txn.commit().await.unwrap();
        } else {
            drop(txn);
        }
        let txn = app.txn_app().await.unwrap();
        let saved = repo::permission::get_many(vec![id.to_string()], &txn, &ctx).await;
        assert_eq!(saved.unwrap().len(), usize::from(commit));
    }
}

#[tokio::test]
async fn an_api_key_cant_make_another() {
    let (app, _dir) = App::test().await;
    let key = || CreateApiKey {
        name: "key".into(),
        owner: None,
        permission: READ,
    };
    let principal = Principal::ApiKey(ApiKeyId::new());
    fails!(
        Error::NotForApiKeys,
        api_key::create(key(), &Ctx::test_as(&app, principal, READ))
    );
    // Unless it's an admin's
    let admin = Ctx::test_as(&app, principal, PermissionSet::ADMIN);
    assert!(api_key::create(key(), &admin).await.is_ok());

    let user = Principal::User(UserId::new());
    fails!(
        Error::NotYourApiKey,
        api_key::create(key(), &Ctx::test_as(&app, user, READ))
    );
}

#[tokio::test]
async fn first_time_setup_is_only_the_first_time() {
    let (app, _dir) = App::test().await;
    let ada = || FirstTimeSetup {
        name: "Ada".into(),
        email: "ada@example.com".into(),
        password: "correct horse".into(),
    };
    // Any user will do, not only an admin
    user::create(bob(NONE), &Ctx::test(&app)).await.unwrap();
    assert!(!user::needs_first_time_setup(&app).await.unwrap());
    fails!(Error::AlreadySetUp, user::first_time_setup(ada(), &app));
}
