# Prun-Stock — Reverse-Engineering Evidence Report

Source analyzed: `C:\Users\Admin\Desktop\PrunstockNew` (shipped artifact, no source code).
Method: static inspection of the PE binary's embedded metadata, project descriptor, data files, print templates, and configuration. No runtime execution. REA MCP tools were unavailable (disk full / server not responding), so all findings below come from direct artifact evidence.

## 1. What the application is

| Fact | Evidence |
|---|---|
| Name: **Prun-Stock**, version 1.0.127.0 | PE version info of `Prun-Stock.exe` |
| Publisher: **GPAC**, copyright 2021 | PE version info |
| Built with **WinDev 24** (PC SOFT), 32-bit x86 native GUI | `file` output: PE32 i386; `wd240pnt.dll`, `Prun-Stock.wdp`, "framework WINDEV" strings in binary |
| Customer: **BARNA INT'L AFRICA SARL**, Cotonou, Benin (IFU 3202112345871, RCCM RB/COT/21 B28783) | printed invoice template `ETAT_Facture_Normalisee_vente2.rtf` |
| Data engine: **HFSQL Classic** (file-based, `.FIC`/`.ndx`/`.mmo`) | `Prun-Stock.wx` → `BASE_1=WinDevHF7`; `Data/` folder contents |
| Deployment: **multi-user over Windows file sharing** — exe + data served from network share `\\CAISSE\PrunstockNew` | `.wx` `INFOEXT_1`, `Prun-Stock - Raccourci.lnk` target `\\CAISSE\PrunstockNew\Prun-Stock.exe`, "CAISSE" = cash-register PC |
| **HFSQL replication** configured | `Prun-Stock.REP` ("Hyper File V7.00 - REP"), connection named `__Connexion__Classic__Replication__` |
| **User groupware (GPU)** enabled | `Gpw_Prun-Stock/` folder, `FEN_GPU_Login`, `GPWUTILISATEUR` tables and `GPU_*` procedures in binary |
| **"États et Requêtes"** (end-user Reports & Queries) enabled | `.wx` `[WDREPORT]` → `\\CAISSE\PrunstockNew\Etats et Requêtes` |
| App is in **real production use** | data timestamps through Oct 2025; `Client.mmo` written May 2026; Facture.FIC = 7.2 MB, LigneFac.ndx = 4 MB |

## 2. Domain model (90 data files — evidence: `.wx` FILE_* list + embedded dictionary in exe)

Grouped by business capability:

- **Catalog**: `Produit` (NumProduit, Photo, CodeFamille→Famille), `Famille`, `MatierePremiere` + `Type_Matierepremiere`, `CATEGORIE`
- **Third parties**: `Client` (NumClient, Civilite, NomClient, TYPE_CLIENT→TYPE_CLIENT), `Fournisseur` (NumFournisseur), `Adr_Facturation`, `Adr_Livraison`, `Ville`, `DESTINATION`, `Agent` + `FONCTION_AGENT`
- **Sales cycle**: `Devis`→`LigneDevis` (quotes), `Commandes`→`LigneCde` + `EtatCommande`, `Facture` (NumFacture, reffacture, referenceTicket)→`LigneFac` (Reference, LibProd), `Avoir` (credit notes), `TYPEFACTURE` (abbreviationType — invoice numbering prefixes like "FA"), `FactureHistorique`/`LigneFacHistorique` (archive)
- **Payments**: `Reglement`→`ModeReglement`, `HistoReglement`, `VERSEMENT`, `Bordereau` (3.4 MB — payment slips), `ECHEANCIER`→`DETAILSECHEANCIER`→`ECHEANCE` (payment schedules with `tauxInteret`), `Caisse` + `OP_CAISSE` (DateHeureOuverture/Fermeture — till open/close), `BANQUE`
- **Stock**: `Stock` (QteEnStock, QteStockVirtuel), `StockInitial`, `StockJournalier`, `EntreeStock`→`LigneEntree`, `SortieStock`→`LigneSortie` + `MotifSortieStock`, `MvtStock` (NUmOperation), `MOUVEMENT`→`TYPE_MOUVEMENT`/`SOUSTYPE_MOUVEMENT`, `INVENTAIRE`→`INVENTAIRE_PRODUIT` (StockDebut, EtatInventaire), `APPROVISIONNEMENT` (SoldeAvant/MontantAppro/SoldeApres)
- **Finance**: `DEPENSES`, `CHARGE`/`TYPE_CHARGE`/`OPERATIONCHARGE`, `OPERATIONS`, `SOURCE`/`SOURCEFINANCE`/`TYPE_SOURCE`
- **Fiscal (MECeF)**: `WDMECeF` (IDWDMECeF, **DateRequest, JSONRequest, DateRespons**), `ParametreMCF` (FirstDate, Acti, NormaliseAuto)
- **Security/audit**: `UTILISATEUR` (identifiant, **motdepasse**, nomcomplet), `UTILISATEUR1`, `Login`, `DROITS` (libdroit, libprofil), `MODULE`, `HABILLITATION`, `JournalIdentification`, `JournalOperation`, `Journal`, `Journal1`, `Journalstock`, `EVENEMENTS`, `ENTRE`/`SORTIE`, `HABILLITATIONJNL`/`MODULEJNL`, `JNL/` (HFSQL journal)
- **Soft-delete audit**: `FactureSUPPR`, `DevisSUPPR`, `CommandesSUPPR`, `SortieStockSUPPR`, `EntreeStockSUPPR`, `BLSUPPR`, `RegSUPPR` — deleted records are copied to tombstone tables rather than destroyed
- **Scratch tables**: `Tmp_ES`, `Tmp_SS`, `Tmp_FV`, `Tmp_AV`, `Tmp_Mvt`, `Produit_Sel`
- **Config**: `Societe`, `Parametre`, `Annee` (fiscal year libAnnee/dateDebut/dateFin), `WDMECeF`, `ParametreMCF`

## 3. Feature: normalized invoicing ("Facture Normalisée" / MECeF) — how it works

Benin's DGI requires certified invoices (MECeF — Module Électronique de Certification de Factures). Evidence chain:

1. **Invoice capture** — `Facture` (NumFacture e.g. `FA00000098`, reffacture, referenceTicket) + `LigneFac` lines; invoice-type prefix comes from `TYPEFACTURE.abbreviationType` (`FA` on the sample). Evidence: dictionary, RTF invoice shows `Facture N : FA00000098`.
2. **Fiscal layout** — printed invoice computes Total TTC, Total HT (18%), Total TVA (18%), **AIB (1%)**, NAP; groups tax by "Groupe d'imposition" (code B @ 18% shown). Evidence: `ETAT_Facture_Normalisee_vente2.rtf` (a real invoice dated 02/06/2023 for client "24 HEURES", seller "VODOUNOU David").
3. **Certification logging** — each normalization attempt stores the request/response: `WDMECeF` fields `DateRequest`, `JSONRequest`, `DateRespons`; `ParametreMCF` holds `FirstDate`, activation flag `Acti`, `NormaliseAuto` (auto-normalize toggle). Evidence: dictionary + `REQ_VenteMCF`, `REQ_FactureNormalisee` queries.
4. **Variants by customer type** — separate report templates for public-sector vs private clients and VAT regimes: `ETAT_Facture_Normalisee_Publique/Privee × TVA_Appliquee / TVA_Exoneree / TVA_Appliquee_Exoneree`, plus `PreFacture`, `PreTicket`, `Ticket_Normalisee_*`, `Bon_livraison_*` (A5/A4 variants). Evidence: ETAT_* strings in binary.
5. **Payments** — `Reglement` linked to `ModeReglement`, bank (`BANQUE`), receipt print `ETAT_RECU`; unpaid tracking via `ECHEANCIER` schedules (`REQ_Imprime_Echeances_dues_Par_Client/Periode`), credit reports `ETAT_Point_Vente_A_Credit`, `REQ_POINT_CREDIT`.
6. **Stock impact** — sale generates `SortieStock`/`LigneSortie` + `MvtStock` (`NUmOperation`) and updates `Stock.QteEnStock`/`QteStockVirtuel`; stock journals `Journalstock`, daily snapshot `StockJournalier`.
7. **Cash cycle** — `OP_CAISSE` till sessions (DateHeureOuverture/Fermeture), `REQ_FondCaisse`, close report `ETAT_ClotCA`/`ETAT_ClotureCA`.
8. **Reversals** — `Avoir` (credit notes with own normalized templates) and tombstone `*SUPPR` tables; dedicated cancellation queries `REQ_Annulaton_Entre/Sortie`, `REQ_Delete_Mouvement_Par_Sortie` etc.

## 4. Other functional modules evidenced

- **Purchasing/receiving**: `EntreeStock`/`LigneEntree`, `APPROVISIONNEMENT` (cash-funded restocking w/ before/after balance), `Commandes`, suppliers (`Fournisseurs.PNG` shows supplier grid: name/phone/address/email — intl suppliers in Benin, Denmark, Mauritania…)
- **Inventory**: `INVENTAIRE`/`INVENTAIRE_PRODUIT` with `EtatInventaire`, `ETAT_INVENTAIRE[_PAR_IDINVENTAIRE]`
- **CRM-ish**: client `TYPE_CLIENT` (private/public → drives invoice template choice), `Civilite`, delivery/billing addresses, `Ville`, `DESTINATION`
- **HR-lite**: `Agent` + `FONCTION_AGENT` (sellers recorded on invoices)
- **Reporting suite**: ~95 ETAT_* templates — sales by client/product/family/seller/period, stock states, expense/charge reports, journal reports, dashboards (`REQ_Graphe`, `FEN_GrapheAutoFAA`)
- **End-user ad-hoc reports**: États & Requêtes shared dir configured
- **Audit**: `Journal*` tables + `EVENEMENTS` + identification/operation journals
- **Licensing**: `REQ_NbUtilisateurAvecLicencePourTelAbonnement` — per-user/subscription license check inside the app
- **Multi-workstation**: SMB share on "CAISSE" + HFSQL replication (.REP) + `Sauvegarde/` + `Data_backup`/`DataBackup_20211112` snapshots
- **Spell-checking**: Hunspell fr_FR/en_US dictionaries bundled

## 5. Problems to fix in the rebuild (evidence-based)

| Issue | Evidence |
|---|---|
| File-based DB over SMB share — corruption risk, no real concurrency, performance ceiling | `.wx` Classic replication connection to `\\CAISSE\...\Data`; HFSQL Classic format |
| **Two parallel user/rights systems** (WinDev GPU tables AND custom UTILISATEUR/DROITS/HABILLITATION/MODULE) — inconsistent authorization | `Gpw_Prun-Stock/*` + `Data/UTILISATEUR*.fic`, `DROITS.fic`, `HABILLITATION.fic` |
| Password column `UTILISATEUR.motdepasse` — hashing unknown, likely weak/plaintext-era design | embedded dictionary |
| Client-side business logic (monolith exe, 76 MB) — no API boundary, hard to secure | binary layout |
| Replication via legacy HFSQL REP + manual folder backups | `.REP`, `Data_backup*`, `Sauvegarde/` |
| Disk on host is **100% full** — backups/logs can't grow; active risk to production data | `df -h` = 48 MB free before cleanup |
| Per-machine install/launch over UNC path, 32-bit, WinDev 24 (2020) | shortcut, PE32 |
| Tombstone tables + Tmp_* scratch tables indicate no transactional integrity guarantees | `*SUPPR`, `Tmp_*` tables + REQ_Delete_* queries |

## 6. Rebuild contract (what the new app must reproduce)

1. Full sales cycle: devis → commande → livraison → facture (normalisée MECeF) → règlement → avoir; ticket mode for POS.
2. Fiscal rules: TVA groups A/B/C/D (18% std), AIB 1%, exonération flags, invoice numbering per TYPEFACTURE prefix, certification request/response journal (WDMECeF equivalent), "groupe d'imposition" summary on prints.
3. Stock: entrées/sorties with motifs, movements ledger, stock réel + virtuel, daily snapshot, inventory sessions, journal.
4. Treasury: caisse sessions open/close + fond de caisse, règlements multi-modes + bordereaux, échéanciers with interest, versements, approvisionnements w/ solde avant/après.
5. Expenses/charges module, banking operations.
6. Security: single RBAC (utilisateur + rôle + module-level habilitation), audit journal, identification journal.
7. Reports: the ~95 documented reports incl. per-client/per-product/per-period sales, credit points, état des stocks, journaux, clôture caisse.
8. Data migration path from 90 HFSQL files.

Evidence files kept in `_analysis/`: `strings_u16.txt` (embedded dictionary + UI strings), `strings_ascii.txt` (queries, reports), `schema_dict.txt` (extracted table→field listing).
