use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    SubAdmin,
    SubUser,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::SubAdmin => "sub_admin",
            Role::SubUser => "sub_user",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "owner" => Some(Role::Owner),
            "sub_admin" => Some(Role::SubAdmin),
            "sub_user" => Some(Role::SubUser),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GlobalPermission {
    #[serde(rename = "users.manage")]
    UsersManage,
    #[serde(rename = "servers.create")]
    ServersCreate,
    #[serde(rename = "servers.delete")]
    ServersDelete,
    #[serde(rename = "settings.manage")]
    SettingsManage,
    #[serde(rename = "audit.view")]
    AuditView,
}

impl GlobalPermission {
    pub fn all() -> Vec<GlobalPermission> {
        vec![
            GlobalPermission::UsersManage,
            GlobalPermission::ServersCreate,
            GlobalPermission::ServersDelete,
            GlobalPermission::SettingsManage,
            GlobalPermission::AuditView,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ServerPermission {
    #[serde(rename = "console.read")]
    ConsoleRead,
    #[serde(rename = "console.write")]
    ConsoleWrite,
    #[serde(rename = "power.control")]
    PowerControl,
    #[serde(rename = "files.read")]
    FilesRead,
    #[serde(rename = "files.write")]
    FilesWrite,
    #[serde(rename = "sftp.access")]
    SftpAccess,
    #[serde(rename = "mods.manage")]
    ModsManage,
    #[serde(rename = "backups.manage")]
    BackupsManage,
    #[serde(rename = "config.edit")]
    ConfigEdit,
    #[serde(rename = "players.manage")]
    PlayersManage,
    #[serde(rename = "startup.edit")]
    StartupEdit,
}

#[derive(Debug, Clone)]
pub struct ActorSubject {
    pub id: String,
    pub role: Role,
    pub global_permissions: HashSet<GlobalPermission>,
}

pub fn has_global_permission(actor: &ActorSubject, perm: GlobalPermission) -> bool {
    match actor.role {
        Role::Owner => true,
        Role::SubAdmin => actor.global_permissions.contains(&perm),
        Role::SubUser => false,
    }
}

/// Validates whether `actor` may create, update, or delete a target user and assign
/// `requested_role` + `requested_perms`, preventing privilege escalation and Owner mutation.
pub fn can_manage_target_user(
    actor: &ActorSubject,
    existing_target: Option<(&str, Role)>,
    requested_role: Role,
    requested_perms: &[GlobalPermission],
) -> Result<(), &'static str> {
    if !has_global_permission(actor, GlobalPermission::UsersManage) {
        return Err("Missing users.manage permission.");
    }

    if requested_role == Role::Owner {
        return Err("The Owner role is unique and cannot be assigned.");
    }

    if let Some((target_id, target_role)) = existing_target {
        if target_role == Role::Owner {
            return Err("The Owner account cannot be modified or deleted by another user.");
        }
        if actor.id == target_id && actor.role != Role::Owner {
            return Err("Sub-Admins cannot modify or delete their own account through user management.");
        }
        if actor.role == Role::SubAdmin && target_role == Role::SubAdmin {
            return Err("Only the Owner can modify or delete Sub-Admin accounts.");
        }
    }

    if requested_role == Role::SubUser && !requested_perms.is_empty() {
        return Err("Sub-User accounts cannot hold global permissions.");
    }

    if actor.role == Role::SubAdmin {
        for perm in requested_perms {
            if !actor.global_permissions.contains(perm) {
                return Err("Cannot grant global permissions that you do not hold.");
            }
        }
        if requested_role == Role::SubAdmin {
            return Err("Only the Owner can create or promote Sub-Admin accounts.");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner() -> ActorSubject {
        ActorSubject {
            id: "owner-1".into(),
            role: Role::Owner,
            global_permissions: HashSet::new(),
        }
    }

    fn sub_admin(perms: &[GlobalPermission]) -> ActorSubject {
        ActorSubject {
            id: "subadmin-1".into(),
            role: Role::SubAdmin,
            global_permissions: perms.iter().copied().collect(),
        }
    }

    #[test]
    fn owner_is_immutable_and_has_all_global_permissions() {
        let own = owner();
        for p in GlobalPermission::all() {
            assert!(has_global_permission(&own, p));
        }
        let sa = sub_admin(&[GlobalPermission::UsersManage, GlobalPermission::ServersCreate]);
        assert!(can_manage_target_user(&sa, Some(("owner-1", Role::Owner)), Role::SubUser, &[]).is_err());
        assert!(can_manage_target_user(&own, Some(("owner-1", Role::Owner)), Role::SubAdmin, &[]).is_err());
    }

    #[test]
    fn sub_admin_can_manage_sub_user_but_cannot_escalate() {
        let sa = sub_admin(&[GlobalPermission::UsersManage]);
        assert!(can_manage_target_user(&sa, None, Role::SubUser, &[]).is_ok());
        assert!(can_manage_target_user(&sa, None, Role::SubAdmin, &[GlobalPermission::UsersManage]).is_err());
        assert!(can_manage_target_user(&sa, None, Role::Owner, &[]).is_err());
        assert!(can_manage_target_user(&sa, None, Role::SubUser, &[GlobalPermission::ServersCreate]).is_err());
    }

    #[test]
    fn sub_user_cannot_manage_any_users() {
        let su = ActorSubject {
            id: "su-1".into(),
            role: Role::SubUser,
            global_permissions: [GlobalPermission::UsersManage].into_iter().collect(),
        };
        assert!(!has_global_permission(&su, GlobalPermission::UsersManage));
        assert!(can_manage_target_user(&su, None, Role::SubUser, &[]).is_err());
    }
}
