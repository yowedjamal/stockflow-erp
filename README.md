# StockFlow

Modern, modular rebuild of **Prun-Stock** (WinDev/HFSQL stock & invoicing ERP
used by BARNA INT'L AFRICA SARL, Cotonou, Benin).

- `_analysis/REVERSE_ENGINEERING.md` — evidence report from the shipped binary
  (90-table schema, MECeF invoicing, caisse, stock ledgers, audit).
- Stack: **Rust + gpui desktop client**, **Axum API server**, **SQLite**
  (LAN multi-user via the server; `DATABASE_URL` switchable to Postgres later).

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
| file DB over `\\CAISSE` SMB share | single writer behind the API, transactions, FKs |
| `*SUPPR` tombstone tables | `status='voided'` + reason + `audit_events` |
| manual journal fan-out | single `audit_events` stream + `stock_movements` ledger |
| client-side everything | business rules + permissions enforced server-side |

## Roadmap (order mirroring the legacy feature map)

1. socle (auth/RBAC/rôles, utilisateurs) + catalogue + tiers — **done**
2. ventes: devis → commande → livraison → facture → avoir, encaissements — **done**
3. fiscalité: transport e-MCeF deux phases, suite des 20 tests DGI, auto-déclaration — **done**
4. stock complet: réceptions, sorties, inventaire, journal — **partiel**
5. caisse: sessions, fond de caisse, clôture — **done** (tickets à imprimer)
6. finances: paiements, dépenses, échéances — **done**
7. achats: commandes fournisseurs, réceptions → entrée stock — **done**
8. états: report engine + the ~95 legacy report set — **à faire**
9. migration: assistant d'import (Prun-Stock/HFSQL, CSV) — **done v1**
