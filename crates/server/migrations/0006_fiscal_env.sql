-- v6: e-MCeF onboarding state — the system must know which environment it
-- talks to (dev portal vs production), keep one API token per environment,
-- and remember whether the SFE auto-declaration dossier was sent to the DGI.
ALTER TABLE fiscal_settings ADD COLUMN environment TEXT NOT NULL DEFAULT 'dev';  -- dev | prod
ALTER TABLE fiscal_settings ADD COLUMN dev_token TEXT NOT NULL DEFAULT '';
ALTER TABLE fiscal_settings ADD COLUMN prod_token TEXT NOT NULL DEFAULT '';
ALTER TABLE fiscal_settings ADD COLUMN declaration_sent INTEGER NOT NULL DEFAULT 0;

-- The key stored so far was a TEST key from the developper portal.
UPDATE fiscal_settings SET dev_token = api_token WHERE api_token <> '';
UPDATE fiscal_settings SET endpoint_url = 'https://developper.impots.bj/sygmef-emcf'
WHERE environment = 'dev';
