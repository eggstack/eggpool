-- Reset the fixture for a real-traffic run.
DELETE FROM requests;
DELETE FROM reservations;
DELETE FROM account_models WHERE model_id IN ('visual-alpha-1','visual-beta-2');
DELETE FROM models WHERE model_id IN ('visual-alpha-1','visual-beta-2','__deprecated__');
