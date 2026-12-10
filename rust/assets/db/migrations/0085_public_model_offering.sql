-- Stores the operator-declared, ordered set of models published on the public site.
CREATE TABLE public_model_offering (
    model_id TEXT PRIMARY KEY,
    position INTEGER NOT NULL CHECK (position >= 0),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (model_id) REFERENCES models(model_id) ON DELETE CASCADE
);

CREATE INDEX public_model_offering_order
    ON public_model_offering (position, model_id);
