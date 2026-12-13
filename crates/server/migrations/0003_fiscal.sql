-- v3: per-company e-MCeF credentials — every install can register its own
-- IFU + API token and go to production (no licence gate, free tier by design).
ALTER TABLE fiscal_settings ADD COLUMN ifu TEXT NOT NULL DEFAULT '';
ALTER TABLE fiscal_settings ADD COLUMN api_token TEXT NOT NULL DEFAULT '';

-- e-MCeF two-phase flow: POST /api/invoice returns a pending uid,
-- PUT /api/invoice/{uid}/confirm returns the security elements to print.
ALTER TABLE fiscal_certifications ADD COLUMN emcf_uid TEXT;
ALTER TABLE fiscal_certifications ADD COLUMN qr_code TEXT;
ALTER TABLE fiscal_certifications ADD COLUMN counters TEXT;
ALTER TABLE fiscal_certifications ADD COLUMN nim TEXT;

-- Extra company fields required by the SFE auto-declaration form (annexe 1).
ALTER TABLE company ADD COLUMN tax_regime TEXT NOT NULL DEFAULT '';   -- REEL | TPS | ...
ALTER TABLE company ADD COLUMN department TEXT NOT NULL DEFAULT '';
ALTER TABLE company ADD COLUMN city TEXT NOT NULL DEFAULT '';
ALTER TABLE company ADD COLUMN arrondissement TEXT NOT NULL DEFAULT '';
ALTER TABLE company ADD COLUMN qip TEXT NOT NULL DEFAULT '';

-- The 20 DGI test invoices from the auto-declaration's annexe 2.
CREATE TABLE fiscal_test_runs (
    id TEXT PRIMARY KEY, test_number INTEGER NOT NULL,
    invoice_type TEXT NOT NULL,              -- FV | FA | EV | EA
    request_payload TEXT NOT NULL,           -- the InvoiceRequestDataDto we sent
    response_payload TEXT,                   -- SecurityElementsDto on confirm
    status TEXT NOT NULL DEFAULT 'pending',  -- pending | done | failed
    error_desc TEXT, code_mecef_dgi TEXT, qr_code TEXT,
    run_at TEXT NOT NULL DEFAULT (datetime('now'))
);
