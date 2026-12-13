-- best-erp schema v1 — normalized replacement for the 90-file HFSQL model.
-- Money: NUMERIC(19,4). IDs: TEXT uuid. Dates: ISO text via sqlx/chrono.

CREATE TABLE company (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, ifu TEXT NOT NULL DEFAULT '',
    rccm TEXT NOT NULL DEFAULT '', address TEXT NOT NULL DEFAULT '',
    phone TEXT NOT NULL DEFAULT '', email TEXT NOT NULL DEFAULT '',
    logo_media_id TEXT
);

CREATE TABLE fiscal_years (
    id TEXT PRIMARY KEY, label TEXT NOT NULL, start TEXT NOT NULL,
    "end" TEXT NOT NULL, is_closed INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE roles (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, description TEXT NOT NULL DEFAULT '');
CREATE TABLE role_grants (
    role_id TEXT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    module TEXT NOT NULL, permissions TEXT NOT NULL, -- JSON array of Permission
    PRIMARY KEY (role_id, module)
);
CREATE TABLE users (
    id TEXT PRIMARY KEY, login TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL,
    password_hash TEXT NOT NULL, role_id TEXT NOT NULL REFERENCES roles(id),
    agent_id TEXT, is_supervisor INTEGER NOT NULL DEFAULT 0,
    is_active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    expires_at TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE product_families (id TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE, name TEXT NOT NULL);
CREATE TABLE categories (id TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE, name TEXT NOT NULL);
CREATE TABLE products (
    id TEXT PRIMARY KEY, reference TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
    family_id TEXT REFERENCES product_families(id), category_id TEXT REFERENCES categories(id),
    photo_media_id TEXT, purchase_price NUMERIC NOT NULL DEFAULT 0,
    sale_price NUMERIC NOT NULL DEFAULT 0, tax_group TEXT NOT NULL DEFAULT 'B',
    reorder_level NUMERIC NOT NULL DEFAULT 0, is_active INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE raw_material_types (id TEXT PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE raw_materials (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, material_type_id TEXT REFERENCES raw_material_types(id),
    purchase_price NUMERIC NOT NULL DEFAULT 0, reorder_level NUMERIC NOT NULL DEFAULT 0
);

CREATE TABLE cities (id TEXT PRIMARY KEY, name TEXT NOT NULL, country TEXT NOT NULL DEFAULT '');
CREATE TABLE clients (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, kind TEXT NOT NULL DEFAULT 'private',
    civility TEXT, name TEXT NOT NULL, ifu TEXT, phone TEXT, email TEXT,
    city_id TEXT REFERENCES cities(id), credit_limit NUMERIC, is_active INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE addresses (
    id TEXT PRIMARY KEY, client_id TEXT NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    kind TEXT NOT NULL, label TEXT, line1 TEXT NOT NULL, city TEXT, country TEXT
);
CREATE TABLE suppliers (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
    phone TEXT, email TEXT, address TEXT, is_active INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE delivery_modes (id TEXT PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE destinations (id TEXT PRIMARY KEY, name TEXT NOT NULL, address TEXT);
CREATE TABLE agent_functions (id TEXT PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE agents (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, first_name TEXT NOT NULL,
    last_name TEXT NOT NULL, function_id TEXT REFERENCES agent_functions(id), address TEXT
);

CREATE TABLE invoice_types (id TEXT PRIMARY KEY, name TEXT NOT NULL, prefix TEXT NOT NULL UNIQUE);
CREATE TABLE number_sequences (
    doc_kind TEXT NOT NULL, prefix TEXT NOT NULL, fiscal_year TEXT NOT NULL,
    next_value INTEGER NOT NULL DEFAULT 1, PRIMARY KEY (doc_kind, prefix, fiscal_year)
);
CREATE TABLE invoices (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, reference TEXT, ticket_reference TEXT,
    type_id TEXT NOT NULL REFERENCES invoice_types(id), client_id TEXT NOT NULL REFERENCES clients(id),
    agent_id TEXT REFERENCES agents(id), order_id TEXT, billing_address_id TEXT,
    shipping_address_id TEXT, delivery_mode_id TEXT, date TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft', is_credit_note INTEGER NOT NULL DEFAULT 0,
    credit_note_of TEXT REFERENCES invoices(id), aib_applies INTEGER NOT NULL DEFAULT 1,
    total_ht NUMERIC NOT NULL DEFAULT 0, total_vat NUMERIC NOT NULL DEFAULT 0,
    total_ttc NUMERIC NOT NULL DEFAULT 0, aib NUMERIC NOT NULL DEFAULT 0,
    net_a_payer NUMERIC NOT NULL DEFAULT 0,
    created_by TEXT NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    voided_at TEXT, void_reason TEXT
);
CREATE TABLE invoice_lines (
    id TEXT PRIMARY KEY, invoice_id TEXT NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
    product_id TEXT REFERENCES products(id), reference TEXT, label TEXT NOT NULL,
    quantity NUMERIC NOT NULL, unit_price NUMERIC NOT NULL, discount NUMERIC NOT NULL DEFAULT 0,
    tax_group TEXT NOT NULL DEFAULT 'B', sort INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE quotes (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, client_id TEXT NOT NULL REFERENCES clients(id),
    date TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'draft', total_ttc NUMERIC NOT NULL DEFAULT 0
);
CREATE TABLE quote_lines (
    id TEXT PRIMARY KEY, quote_id TEXT NOT NULL REFERENCES quotes(id) ON DELETE CASCADE,
    product_id TEXT, label TEXT NOT NULL, quantity NUMERIC NOT NULL,
    unit_price NUMERIC NOT NULL, discount NUMERIC NOT NULL DEFAULT 0
);
CREATE TABLE orders (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, client_id TEXT NOT NULL REFERENCES clients(id),
    quote_id TEXT REFERENCES quotes(id), status TEXT NOT NULL DEFAULT 'open', date TEXT NOT NULL
);

CREATE TABLE banks (id TEXT PRIMARY KEY, name TEXT NOT NULL, account TEXT);
CREATE TABLE payment_modes (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, is_cash INTEGER NOT NULL DEFAULT 0, bank_id TEXT REFERENCES banks(id)
);
CREATE TABLE payments (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, invoice_id TEXT NOT NULL REFERENCES invoices(id),
    mode_id TEXT NOT NULL REFERENCES payment_modes(id), bank_id TEXT REFERENCES banks(id),
    amount NUMERIC NOT NULL, date TEXT NOT NULL, instrument_ref TEXT, comment TEXT,
    recorded_by TEXT NOT NULL REFERENCES users(id), voided_at TEXT
);
CREATE TABLE payment_slips (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, date TEXT NOT NULL,
    bank_id TEXT REFERENCES banks(id), total NUMERIC NOT NULL DEFAULT 0
);
CREATE TABLE payment_schedules (
    id TEXT PRIMARY KEY, invoice_id TEXT NOT NULL REFERENCES invoices(id),
    date TEXT NOT NULL, total NUMERIC NOT NULL, interest_rate NUMERIC NOT NULL DEFAULT 0
);
CREATE TABLE installments (
    id TEXT PRIMARY KEY, schedule_id TEXT NOT NULL REFERENCES payment_schedules(id) ON DELETE CASCADE,
    number INTEGER NOT NULL, due_date TEXT NOT NULL, amount NUMERIC NOT NULL,
    paid_at TEXT, notes TEXT
);
CREATE TABLE deposits (
    id TEXT PRIMARY KEY, date TEXT NOT NULL, amount NUMERIC NOT NULL,
    destination TEXT NOT NULL DEFAULT '', recorded_by TEXT NOT NULL REFERENCES users(id)
);
CREATE TABLE tills (id TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE, name TEXT NOT NULL);
CREATE TABLE till_sessions (
    id TEXT PRIMARY KEY, till_id TEXT NOT NULL REFERENCES tills(id),
    opened_at TEXT NOT NULL, closed_at TEXT, opening_float NUMERIC NOT NULL DEFAULT 0,
    closing_counted NUMERIC, closing_expected NUMERIC, opened_by TEXT NOT NULL REFERENCES users(id)
);

CREATE TABLE stock_levels (
    product_id TEXT PRIMARY KEY REFERENCES products(id),
    physical NUMERIC NOT NULL DEFAULT 0, reserved NUMERIC NOT NULL DEFAULT 0
);
CREATE TABLE stock_movements (
    id TEXT PRIMARY KEY, product_id TEXT NOT NULL REFERENCES products(id),
    kind TEXT NOT NULL, reason_id TEXT, quantity NUMERIC NOT NULL,
    document_type TEXT, document_id TEXT, operation_no TEXT, warehouse TEXT,
    at TEXT NOT NULL DEFAULT (datetime('now')), recorded_by TEXT NOT NULL REFERENCES users(id)
);
CREATE INDEX idx_stock_mov_product ON stock_movements(product_id);
CREATE TABLE issue_reasons (id TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE, name TEXT NOT NULL);
CREATE TABLE goods_receipts (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, supplier_id TEXT REFERENCES suppliers(id),
    date TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'draft'
);
CREATE TABLE goods_receipt_lines (
    id TEXT PRIMARY KEY, receipt_id TEXT NOT NULL REFERENCES goods_receipts(id) ON DELETE CASCADE,
    product_id TEXT NOT NULL REFERENCES products(id), quantity NUMERIC NOT NULL, unit_cost NUMERIC NOT NULL DEFAULT 0
);
CREATE TABLE stock_issues (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, reason_id TEXT NOT NULL REFERENCES issue_reasons(id),
    date TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'draft'
);
CREATE TABLE stock_issue_lines (
    id TEXT PRIMARY KEY, issue_id TEXT NOT NULL REFERENCES stock_issues(id) ON DELETE CASCADE,
    product_id TEXT NOT NULL REFERENCES products(id), quantity NUMERIC NOT NULL
);
CREATE TABLE inventory_sessions (
    id TEXT PRIMARY KEY, started_at TEXT NOT NULL, ended_at TEXT, state TEXT NOT NULL DEFAULT 'open'
);
CREATE TABLE inventory_lines (
    id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES inventory_sessions(id) ON DELETE CASCADE,
    product_id TEXT NOT NULL REFERENCES products(id), expected NUMERIC NOT NULL DEFAULT 0, counted NUMERIC
);

CREATE TABLE funding_source_types (id TEXT PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE funding_sources (id TEXT PRIMARY KEY, name TEXT NOT NULL, source_type_id TEXT REFERENCES funding_source_types(id));
CREATE TABLE expenses (
    id TEXT PRIMARY KEY, date TEXT NOT NULL, label TEXT NOT NULL, amount NUMERIC NOT NULL,
    source_id TEXT REFERENCES funding_sources(id), charge_type_id TEXT,
    recorded_by TEXT NOT NULL REFERENCES users(id)
);
CREATE TABLE charge_types (id TEXT PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE charge_operations (
    id TEXT PRIMARY KEY, charge_type_id TEXT NOT NULL REFERENCES charge_types(id),
    date TEXT NOT NULL, amount NUMERIC NOT NULL, entered_at TEXT NOT NULL DEFAULT (datetime('now')),
    label TEXT NOT NULL DEFAULT ''
);
CREATE TABLE treasury_operations (
    id TEXT PRIMARY KEY, date TEXT NOT NULL, label TEXT NOT NULL, amount NUMERIC NOT NULL,
    source_id TEXT, bank_id TEXT REFERENCES banks(id), recorded_by TEXT NOT NULL REFERENCES users(id)
);
CREATE TABLE cash_replenishments (
    id TEXT PRIMARY KEY, date TEXT NOT NULL, time TEXT NOT NULL DEFAULT '',
    balance_before NUMERIC NOT NULL, amount NUMERIC NOT NULL, balance_after NUMERIC NOT NULL,
    recorded_by TEXT NOT NULL REFERENCES users(id)
);

CREATE TABLE fiscal_certifications (
    id TEXT PRIMARY KEY, invoice_id TEXT NOT NULL REFERENCES invoices(id),
    requested_at TEXT NOT NULL, request_payload TEXT NOT NULL,
    responded_at TEXT, response_payload TEXT,
    status TEXT NOT NULL DEFAULT 'pending', certificate_ref TEXT
);
CREATE TABLE fiscal_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1), enabled INTEGER NOT NULL DEFAULT 0,
    auto_normalize INTEGER NOT NULL DEFAULT 0, first_date TEXT, endpoint_url TEXT
);

CREATE TABLE audit_events (
    id TEXT PRIMARY KEY, at TEXT NOT NULL DEFAULT (datetime('now')),
    user_id TEXT, action TEXT NOT NULL, entity_type TEXT NOT NULL,
    entity_id TEXT, detail TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX idx_audit_at ON audit_events(at);

CREATE TABLE import_batches (
    id TEXT PRIMARY KEY, source_kind TEXT NOT NULL, source_label TEXT NOT NULL,
    started_at TEXT NOT NULL DEFAULT (datetime('now')), finished_at TEXT,
    status TEXT NOT NULL DEFAULT 'running', stats TEXT NOT NULL DEFAULT '{}'
);
CREATE TABLE import_items (
    id TEXT PRIMARY KEY, batch_id TEXT NOT NULL REFERENCES import_batches(id) ON DELETE CASCADE,
    entity_type TEXT NOT NULL, source_key TEXT, status TEXT NOT NULL,
    error TEXT, payload TEXT NOT NULL DEFAULT '{}'
);

-- Bootstrap: supervisor role only. The server seeds the first admin user at
-- startup when `users` is empty (proper argon2 hash generated in code).
INSERT INTO roles (id, name, description) VALUES ('role-supervisor', 'Superviseur', 'Full access');
