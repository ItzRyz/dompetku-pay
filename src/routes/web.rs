use laravel::auth::Authenticate;
use laravel::inertia::{self, props};
use laravel::prelude::*;

use crate::http::handlers::{auth, checkout, dashboard, groups, merchant};

pub fn routes(route: &mut Router) {
    route.get("/", async || {
        inertia::render("Welcome", props! { "laravelVersion" => laravel::VERSION })
    });
    route.get("/register", auth::show_register);
    route.post("/register", auth::register);
    route.get("/login", auth::show_login);
    route.post("/login", auth::login);

    route.middleware(Authenticate).group(|route| {
        route.get("/dashboard", dashboard::show);
        route.post("/logout", auth::logout);

        route.post("/groups", groups::store);
        route.get("/groups/{group}", groups::show);
        route.post("/groups/{group}/members", groups::add_member);
        route.post("/groups/{group}/expenses", groups::add_expense);
        route.post("/groups/{group}/settle", groups::settle);

        route.get("/merchant", merchant::show);
        route.post("/merchant", merchant::register);
        route.get("/pay/{invoice}", checkout::show);
        route.post("/pay/{invoice}", checkout::pay);
    });
}
