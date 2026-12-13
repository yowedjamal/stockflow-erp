-- v2: complete the sales cycle — order lines, delivery notes (bons de livraison),
-- receipt/issue docs already exist; adds quote→order→delivery→invoice chain support.

CREATE TABLE order_lines (
    id TEXT PRIMARY KEY, order_id TEXT NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    product_id TEXT REFERENCES products(id), reference TEXT, label TEXT NOT NULL,
    quantity NUMERIC NOT NULL, unit_price NUMERIC NOT NULL, discount NUMERIC NOT NULL DEFAULT 0,
    tax_group TEXT NOT NULL DEFAULT 'B', sort INTEGER NOT NULL DEFAULT 0
);

-- Delivery notes — legacy BLSUPPR tombstones proved these get deleted/voided;
-- status column replaces that.
CREATE TABLE delivery_notes (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE, order_id TEXT REFERENCES orders(id),
    client_id TEXT NOT NULL REFERENCES clients(id), date TEXT NOT NULL,
    delivery_mode_id TEXT REFERENCES delivery_modes(id),
    status TEXT NOT NULL DEFAULT 'draft', -- draft | delivered | invoiced | voided
    created_by TEXT NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL DEFAULT (datetime('now')), voided_at TEXT, void_reason TEXT
);
CREATE TABLE delivery_note_lines (
    id TEXT PRIMARY KEY, note_id TEXT NOT NULL REFERENCES delivery_notes(id) ON DELETE CASCADE,
    product_id TEXT REFERENCES products(id), label TEXT NOT NULL,
    quantity NUMERIC NOT NULL, sort INTEGER NOT NULL DEFAULT 0
);

-- Payment history rows are immutable (HistoReglement was a shadow copy — here a view suffices),
-- but schedule reminders need a list endpoint → index on due_date.
CREATE INDEX idx_installments_due ON installments(due_date);
CREATE INDEX idx_payments_invoice ON payments(invoice_id);
CREATE INDEX idx_invoices_client_date ON invoices(client_id, date);
CREATE INDEX idx_order_lines_order ON order_lines(order_id);
