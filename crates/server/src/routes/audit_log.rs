//! Audit trail — read access to the immutable `audit_events` stream.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use best_domain::{Module, Permission};
use serde_json::Value;

use super::shared::to_json;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

/// GET /audit — newest 300 events: who did what, on what, when.
/// Actions and entity types are translated to French server-side so the
/// table reads plainly (was: raw enum/table names).
pub async fn journal(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    let rows = sqlx::query(
        "SELECT strftime('%d/%m/%Y %H:%M', ae.at) AS at,
                COALESCE(u.display_name, u.login, 'Système') AS display_name,
                CASE ae.action
                    WHEN 'login' THEN 'Connexion'
                    WHEN 'login_failed' THEN 'Connexion refusée'
                    WHEN 'logout' THEN 'Déconnexion'
                    WHEN 'create' THEN 'Création'
                    WHEN 'update' THEN 'Modification'
                    WHEN 'delete' THEN 'Suppression'
                    WHEN 'void' THEN 'Annulation'
                    WHEN 'print' THEN 'Impression'
                    WHEN 'export' THEN 'Export'
                    WHEN 'fiscal_normalize' THEN 'Certification DGI'
                    WHEN 'import' THEN 'Import de données'
                    WHEN 'permission_denied' THEN 'Accès refusé'
                    ELSE ae.action END AS action,
                CASE ae.entity_type
                    WHEN 'invoice' THEN 'Facture'
                    WHEN 'quote' THEN 'Devis'
                    WHEN 'order' THEN 'Commande'
                    WHEN 'delivery_note' THEN 'Bon de livraison'
                    WHEN 'purchase_order' THEN 'Commande fournisseur'
                    WHEN 'goods_receipt' THEN 'Réception'
                    WHEN 'client' THEN 'Client'
                    WHEN 'supplier' THEN 'Fournisseur'
                    WHEN 'product' THEN 'Produit'
                    WHEN 'user' THEN 'Utilisateur'
                    WHEN 'payment' THEN 'Règlement'
                    WHEN 'expense' THEN 'Dépense'
                    WHEN 'till_session' THEN 'Session de caisse'
                    WHEN 'stock_movement' THEN 'Mouvement de stock'
                    WHEN 'fiscal_settings' THEN 'Paramètres DGI'
                    WHEN 'company' THEN 'Entreprise'
                    WHEN 'import_batch' THEN 'Import'
                    ELSE ae.entity_type END AS entity_type,
                ae.detail
         FROM audit_events ae LEFT JOIN users u ON u.id = ae.user_id
         ORDER BY ae.at DESC, ae.id DESC LIMIT 300",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows.iter().map(to_json).collect()))
}
