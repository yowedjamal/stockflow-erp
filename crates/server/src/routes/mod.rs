mod audit_log;
mod clients;
mod company;
mod dashboard;
mod deliveries;
mod finance;
mod fiscal;
mod import;
mod invoices;
mod meta;
mod orders;
mod print;
mod products;
mod purchases;
mod quotes;
mod reports;
mod shared;
mod stock;
mod suppliers;
mod tills;
mod users;

use std::sync::Arc;

use axum::routing::{get, post};
use axum::Router;

use crate::auth;
use crate::state::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/health", get(meta::health))
        .route("/dashboard", get(dashboard::get))
        .route("/modules", get(meta::modules))
        .route("/auth/login", post(auth::login))
        .route("/auth/me", get(auth::me))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/change-password", post(auth::change_password))
        .route("/products", get(products::list).post(products::create))
        .route(
            "/products/{id}",
            get(products::get)
                .put(products::update)
                .delete(products::delete),
        )
        .route("/clients", get(clients::list).post(clients::create))
        .route(
            "/clients/{id}",
            get(clients::get)
                .put(clients::update)
                .delete(clients::delete),
        )
        .route("/suppliers", get(suppliers::list).post(suppliers::create))
        .route(
            "/suppliers/{id}",
            axum::routing::put(suppliers::update).delete(suppliers::delete),
        )
        .route(
            "/purchase-orders",
            get(purchases::list).post(purchases::create),
        )
        .route("/purchase-orders/{id}", get(purchases::get))
        .route("/purchase-orders/{id}/receive", post(purchases::receive))
        .route("/purchase-orders/{id}/cancel", post(purchases::cancel))
        .route("/goods-receipts", get(purchases::list_receipts))
        .route("/payments", get(finance::list_payments))
        .route("/payment-modes", get(finance::payment_modes))
        .route(
            "/expenses",
            get(finance::list_expenses).post(finance::create_expense),
        )
        .route("/charge-types", get(finance::charge_types))
        .route("/invoices", get(invoices::list).post(invoices::create))
        .route("/invoices/{id}", get(invoices::get))
        .route("/invoices/{id}/normalize", post(invoices::normalize))
        .route("/invoices/{id}/void", post(invoices::void_invoice))
        .route(
            "/invoices/{id}/payments",
            get(invoices::list_payments).post(invoices::add_payment),
        )
        .route("/invoices/{id}/credit-note", post(invoices::credit_note))
        .route("/invoices/{id}/schedule", post(invoices::add_schedule))
        .route("/quotes", get(quotes::list).post(quotes::create))
        .route("/quotes/{id}", get(quotes::get))
        .route("/quotes/{id}/to-order", post(quotes::to_order))
        .route("/orders", get(orders::list))
        .route("/orders/{id}", get(orders::get))
        .route("/orders/{id}/to-invoice", post(orders::to_invoice))
        .route("/orders/{id}/to-delivery", post(orders::to_delivery))
        .route("/delivery-notes", get(deliveries::list))
        .route("/delivery-notes/{id}", get(deliveries::get))
        .route(
            "/delivery-notes/{id}/delivered",
            post(deliveries::mark_delivered),
        )
        .route("/delivery-notes/{id}/void", post(deliveries::void_note))
        .route("/tills", get(tills::list))
        .route("/till-sessions/current", get(tills::current))
        .route("/till-sessions", post(tills::open))
        .route("/till-sessions/{id}/close", post(tills::close))
        .route("/installments/due", get(invoices::due_installments))
        .route(
            "/fiscal/settings",
            get(fiscal::get_settings).put(fiscal::put_settings),
        )
        .route("/fiscal/status", get(fiscal::status))
        .route("/fiscal/journal", get(fiscal::journal))
        .route(
            "/fiscal/test-suite",
            get(fiscal::test_suite_status).post(fiscal::run_test_suite),
        )
        .route("/fiscal/declaration", get(fiscal::declaration))
        .route("/print/{kind}/{id}", get(print::doc))
        .route("/import/sources", get(import::sources))
        .route(
            "/import/batches",
            get(import::batches).post(import::start_batch),
        )
        .route("/import/batches/{id}", get(import::batch_detail))
        .route("/company", get(company::get).put(company::put))
        .route("/setup/status", get(company::setup_status))
        .route("/reports/sales-journal", get(reports::sales_journal))
        .route("/reports/sales-by-client", get(reports::sales_by_client))
        .route("/reports/sales-by-product", get(reports::sales_by_product))
        .route("/reports/stock-state", get(reports::stock_state))
        .route("/reports/stock-journal", get(reports::stock_journal))
        .route("/reports/client-balances", get(reports::client_balances))
        .route("/stock/levels", get(stock::levels))
        .route(
            "/stock/movements",
            get(stock::movements).post(stock::post_movement),
        )
        .route("/audit", get(audit_log::journal))
        .route("/users", get(users::list).post(users::create))
        .route("/users/{id}", axum::routing::put(users::update))
        .route("/users/{id}/reset-password", post(users::reset_password))
        .route("/roles", get(users::list_roles).post(users::create_role))
        .route("/roles/{id}", axum::routing::delete(users::delete_role))
        .route(
            "/roles/{id}/grants",
            get(users::role_grants).put(users::put_role_grants),
        )
}
