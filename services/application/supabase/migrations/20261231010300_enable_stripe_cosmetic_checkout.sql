-- Enable Stripe checkout by default for cosmetic purchases across all environments.
BEGIN;

UPDATE app.cosmetic_checkout
SET provider = 'stripe'
WHERE provider = 'off';

COMMIT;
