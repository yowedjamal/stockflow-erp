# StockFlow

A modern, modular rebuild of **Prun-Stock** — a WinDev/HFSQL stock & invoicing
ERP used by a distribution business in Cotonou, Benin. Rewritten from scratch
in Rust, with **Bénin e-MECeF fiscal compliance** built in.

- Stack: **Rust + gpui desktop client**, **Axum REST API**, **SQLite**
  (LAN multi-user via the server; `DATABASE_URL` switchable to Postgres later).
- License: **AGPL-3.0** — see [LICENSE](LICENSE).

![StockFlow — granular role-permission matrix](docs/screenshot.png)

## Features

- **Sales** — quotes → orders → deliveries → invoices → credit notes, payments
- **e-MECeF invoicing** — two-phase DGI normalization (POST + confirm), signed
  QR code and MECeF band on printed invoices, official 20-scenario test suite,
  self-declaration dossier generator (printable annexes for the DGI)
- **POS / caisse** — till sessions, cash float, closing
- **Stock** — receptions, issues, inventory, movement ledger
- **Purchasing** — supplier orders → stock reception
- **Finance** — payments, expenses, due dates
- **Granular RBAC** — role-permission matrix (11 modules × 7 permissions),
  custom roles, per-user activation, audit journal
- **Import** — assistant for migrating legacy data (CSV / HFSQL)
- **Audit & fiscal journals** — every user action and every DGI exchange
  logged and visible in-app

## Layout

    crates/
      domain    clean-room domain model + fiscal math (TVA groups, AIB, totals)
      server    Axum REST API — argon2 auth, session tokens, module RBAC,
                transactions, audit_events
      app       gpui desktop shell (module nav + API client)
      migrate   source-agnostic import framework (CSV dir + HFSQL-via-ODBC)

## Run

    # requires ~2 GB free disk for cargo build
    set DATABASE_URL=sqlite:best-erp.db?mode=rwc
    set BIND_ADDR=0.0.0.0:8080
    cargo run -p best-server        # seeds admin/admin on first launch (change it!)
    cargo run -p best-app           # desktop client

    # dry-run a data import
    cargo run -p best-migrate -- --source csv --dir path\to\export

## Security posture vs legacy

| Legacy (evidence) | Now |
|---|---|
| dual GPU + UTILISATEUR auth | one argon2id RBAC, Bearer sessions (12 h, hashed at rest) |
| file DB over SMB share | single writer behind the API, transactions, FKs |
| `*SUPPR` tombstone tables | `status='voided'` + reason + `audit_events` |
| manual journal fan-out | single `audit_events` stream + `stock_movements` ledger |
| client-side everything | business rules + permissions enforced server-side |

## Roadmap (order mirroring the legacy feature map)

1. socle (auth/RBAC/rôles granulaires, utilisateurs) + catalogue + tiers — **done**
2. ventes: devis → commande → livraison → facture → avoir, encaissements — **done**
3. fiscalité: transport e-MCeF deux phases, suite des 20 tests DGI, auto-déclaration — **done**
4. stock complet: réceptions, sorties, inventaire, journal — **partial**
5. caisse: sessions, fond de caisse, clôture — **done** (tickets à imprimer)
6. finances: paiements, dépenses, échéances — **done**
7. achats: commandes fournisseurs, réceptions → entrée stock — **done**
8. états: report engine + the ~95 legacy report set — **todo**
9. migration: assistant d'import (HFSQL, CSV) — **done v1**

## Contributing

Issues and pull requests welcome. Please keep `cargo clippy -p best-server
-p best-app -- -D warnings` clean and test against a fresh SQLite file.
