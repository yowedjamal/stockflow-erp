-- Purchase orders (approvisionnement) + starter roles/grants so non-admin
-- users can be created with meaningful permissions.

CREATE TABLE IF NOT EXISTS purchase_orders (
    id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE,
    supplier_id TEXT NOT NULL REFERENCES suppliers(id),
    status TEXT NOT NULL DEFAULT 'open', date TEXT NOT NULL,
    total NUMERIC NOT NULL DEFAULT 0,
    created_by TEXT NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS purchase_order_lines (
    id TEXT PRIMARY KEY,
    po_id TEXT NOT NULL REFERENCES purchase_orders(id) ON DELETE CASCADE,
    product_id TEXT NOT NULL REFERENCES products(id),
    label TEXT NOT NULL,
    quantity NUMERIC NOT NULL, unit_cost NUMERIC NOT NULL DEFAULT 0,
    sort INTEGER NOT NULL DEFAULT 0
);

-- Roles: ids must be real UUIDs (users.role_id is parsed as one).
INSERT OR IGNORE INTO roles (id, name, description) VALUES
    ('5e1f0000-0000-4000-8000-000000000001', 'Vendeur',   'Vendre : devis, commandes, factures, encaissements'),
    ('5e1f0000-0000-4000-8000-000000000002', 'Caissier',  'Caisse : ouvrir/fermer, encaisser'),
    ('5e1f0000-0000-4000-8000-000000000003', 'Magasinier','Stock : réceptions, sorties, inventaire');

INSERT OR IGNORE INTO role_grants (role_id, module, permissions) VALUES
    -- Vendeur
    ('5e1f0000-0000-4000-8000-000000000001', 'catalog',   '["read"]'),
    ('5e1f0000-0000-4000-8000-000000000001', 'tiers',     '["read","create"]'),
    ('5e1f0000-0000-4000-8000-000000000001', 'sales',     '["read","create","print"]'),
    ('5e1f0000-0000-4000-8000-000000000001', 'pos',       '["read","create"]'),
    ('5e1f0000-0000-4000-8000-000000000001', 'payments',  '["read","create"]'),
    ('5e1f0000-0000-4000-8000-000000000001', 'reports',   '["read","print"]'),
    -- Caissier
    ('5e1f0000-0000-4000-8000-000000000002', 'pos',       '["read","create","validate"]'),
    ('5e1f0000-0000-4000-8000-000000000002', 'payments',  '["read","create"]'),
    ('5e1f0000-0000-4000-8000-000000000002', 'sales',     '["read"]'),
    ('5e1f0000-0000-4000-8000-000000000002', 'reports',   '["read"]'),
    -- Magasinier
    ('5e1f0000-0000-4000-8000-000000000003', 'catalog',   '["read","update"]'),
    ('5e1f0000-0000-4000-8000-000000000003', 'stock',     '["read","create","validate"]'),
    ('5e1f0000-0000-4000-8000-000000000003', 'purchasing','["read","create","validate"]'),
    ('5e1f0000-0000-4000-8000-000000000003', 'tiers',     '["read"]');

-- Funding source "Caisse" so expenses can be recorded without manual setup.
INSERT OR IGNORE INTO funding_source_types (id, name) VALUES ('fst-cash', 'Caisse');
INSERT OR IGNORE INTO funding_sources (id, name, source_type_id) VALUES
    ('fs-cash', 'Caisse principale', 'fst-cash');
INSERT OR IGNORE INTO charge_types (id, name) VALUES
    ('ct-loyer', 'Loyer'), ('ct-transport', 'Transport'),
    ('ct-fournitures', 'Fournitures'), ('ct-salaires', 'Salaires'),
    ('ct-divers', 'Divers');

-- Repair mojibake names written by 0004 on databases that already ran it.
UPDATE payment_modes SET name = 'Espèces'         WHERE id = 'pm-cash';
UPDATE payment_modes SET name = 'Chèque'          WHERE id = 'pm-cheque';
UPDATE issue_reasons SET name = 'Produit périmé'  WHERE id = 'ir-expired';
