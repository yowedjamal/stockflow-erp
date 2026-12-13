-- Starter reference data so a brand-new installation can issue its first
-- invoice, take payments and open a till without any manual database work.

INSERT OR IGNORE INTO invoice_types (id, name, prefix) VALUES
    ('it-fa', 'Facture de vente', 'FA');

INSERT OR IGNORE INTO payment_modes (id, name, is_cash) VALUES
    ('pm-cash', 'Espèces', 1),
    ('pm-momo', 'Mobile Money', 0),
    ('pm-transfer', 'Virement', 0),
    ('pm-cheque', 'Chèque', 0),
    ('pm-card', 'Carte bancaire', 0);

INSERT OR IGNORE INTO tills (id, code, name) VALUES
    ('till-1', 'CAISSE1', 'Caisse principale');

INSERT OR IGNORE INTO issue_reasons (id, code, name) VALUES
    ('ir-breakage', 'CASSE', 'Casse'),
    ('ir-loss', 'PERTE', 'Perte ou vol'),
    ('ir-internal', 'INTERNE', 'Usage interne'),
    ('ir-expired', 'PERIME', 'Produit périmé');
