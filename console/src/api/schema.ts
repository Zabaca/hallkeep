// Made of docs/api/openapi.json by tests/api-types. Not to be changed by hand.

export interface paths {
    "/api/v1/me": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Says who is calling, and what they may do in which organization.
         * @description Needs no permission, only a key or a session.
         */
        get: operations["whoami"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows the organization.
         * @description Needs the permission `read`.
         */
        get: operations["get_organization"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/access": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the access that was given, to people and to groups.
         * @description Someone can open an app through a group too, so ask for the groups of a person as well as for the person. Needs the permission `read`.
         */
        get: operations["list_access"];
        put?: never;
        /**
         * Lets a person or everyone in a group open an app.
         * @description Needs the permission `manage_access`.
         */
        post: operations["grant_access"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/access/{access}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /**
         * Takes away access that was given.
         * @description Someone who was also given access in another way, such as through a group, keeps that. The answer is what was taken away. Needs the permission `manage_access`.
         */
        delete: operations["remove_access"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the apps that belong to the organization.
         * @description Needs the permission `read`.
         */
        get: operations["list_apps"];
        put?: never;
        /**
         * Adds an app that signs people in with OpenID Connect.
         * @description The answer has all that the app's own settings page asks for, and its secret, which is never shown again. Nobody can open the app until they are given access. Needs the permission `manage_apps`.
         */
        post: operations["add_app"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows one app, with what its own settings page asks for, but for the secret.
         * @description Needs the permission `read`.
         */
        get: operations["get_app"];
        put?: never;
        post?: never;
        /**
         * Removes an app, and with it all access to it.
         * @description Nobody can sign in to it any more. Adding it again gives it another client id and secret. To stop it for a while, set "enabled" to false instead. The answer is the app as it was. Needs the permission `manage_apps`.
         */
        delete: operations["remove_app"];
        options?: never;
        head?: never;
        /**
         * Changes what is sent of an app, and leaves the rest as it is.
         * @description A list that is sent takes the place of the whole list that is there. Its id, its client id and whether it is public never change. Needs the permission `manage_apps`.
         */
        patch: operations["change_app"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/front-check": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows the front check of an app, with what the proxy has to be told, but for its key.
         * @description Needs the permission `read`.
         */
        get: operations["get_front_check"];
        put?: never;
        /**
         * Puts a front check before an app that knows nothing of sign-in: its proxy then asks Hallkeep about each request.
         * @description The answer has the key that the proxy shows, which is never shown again. The app is closed only once its proxy asks and nobody can reach it around the proxy: docs/front-check has a configuration for nginx, Caddy, Traefik and Envoy. People can be sent back to the host from signing in as soon as this is done. Needs the permission `manage_apps`.
         */
        post: operations["add_front_check"];
        /**
         * Ends the front check of an app.
         * @description Its proxy is refused from then on, so nobody reaches the app through it. The answer is the front check as it was. Needs the permission `manage_apps`.
         */
        delete: operations["end_front_check"];
        options?: never;
        head?: never;
        /**
         * Changes what is sent of a front check, and leaves the rest as it is.
         * @description A list that is sent takes the place of the whole list that is there. With another host, everyone signs in anew. Needs the permission `manage_apps`.
         */
        patch: operations["change_front_check"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/front-check/proxy-key": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Makes a new key for the proxy of an app, in place of the one it has.
         * @description The one before stops working at once, so nobody reaches the app until the proxy has the new one. Needs the permission `manage_apps`.
         */
        post: operations["new_proxy_key"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/secret": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Makes a new secret for an app, in place of the one it has.
         * @description The one before stops working at once, so nobody can sign in to the app until it has the new one. Needs the permission `manage_apps`.
         */
        post: operations["new_app_secret"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/audit-log": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists what happened in the organization and who did it, the newest first.
         * @description That an app was opened means that a sign-in to it was allowed and handed out. Whether the app then took it, Hallkeep cannot see. Needs the permission `read_audit_log`.
         */
        get: operations["list_audit_log"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/groups": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the groups.
         * @description Needs the permission `read`.
         */
        get: operations["list_groups"];
        put?: never;
        /**
         * Adds a group with nobody in it.
         * @description Needs the permission `manage_groups`.
         */
        post: operations["add_group"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/groups/{group}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows one group.
         * @description Needs the permission `read`.
         */
        get: operations["get_group"];
        put?: never;
        post?: never;
        /**
         * Removes a group, and with it the access that was given to it.
         * @description Its members lose the apps that they had through this group alone. The answer is the group as it was. Needs the permission `manage_groups`.
         */
        delete: operations["remove_group"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/groups/{group}/members": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists who is in a group.
         * @description Needs the permission `read`.
         */
        get: operations["list_group_members"];
        put?: never;
        /**
         * Puts a person in a group, which gives them the access that the group has.
         * @description Needs the permission `manage_groups`.
         */
        post: operations["add_group_member"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/groups/{group}/members/{person}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /**
         * Takes a person out of a group, which takes the access they had through it.
         * @description The answer is the person as they are now. Needs the permission `manage_groups`.
         */
        delete: operations["remove_group_member"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/keys": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the keys, also those that have ended, with the agents they are for.
         * @description Needs the permission `read`.
         */
        get: operations["list_keys"];
        put?: never;
        /**
         * Makes a key for an agent, and the agent too when it is not there yet.
         * @description The key itself is only in this answer. Nobody can make one with a role above their own, and a key cannot make one that works longer than itself. Needs the permission `manage_agents`.
         */
        post: operations["add_key"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/keys/{key}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /**
         * Ends a key, which stops working at once and stays in the list.
         * @description A key that ended before stays as it was. To change keys without a gap, make another for the same agent first. Needs the permission `manage_agents`.
         */
        delete: operations["end_key"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/people": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the people of the organization.
         * @description Needs the permission `read`.
         */
        get: operations["list_people"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/people/{person}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows one person, also after they have left.
         * @description Needs the permission `read`.
         */
        get: operations["get_person"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        /** @description Access to an app, as it was given. */
        Access: {
            app: components["schemas"]["Short"];
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            group: components["schemas"]["Short"] | null;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            person: components["schemas"]["Who"] | null;
            /**
             * @description What it makes them in the app. Null when it says nothing about that.
             * @example null
             */
            role: string | null;
        };
        /** @description Part of a list. */
        AccessList: {
            items: components["schemas"]["Access"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /**
         * @description Access to give, to either a person or a group.
         * @example {
         *       "app": "grafana-prod",
         *       "group": "staff"
         *     }
         */
        AccessToGrant: {
            /** @description The app's id or its short name. */
            app: string;
            /** @description The group's id or its short name. Leave it out for a person. */
            group?: string;
            /**
             * Format: uuid
             * @description The person's id, from the list of people. Leave it out for a group.
             */
            person?: string;
        };
        /** @description Who did something. */
        Actor: {
            /**
             * Format: uuid
             * @description Of the agent, or of the person's place in this organization. Null for the others.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string | null;
            kind: components["schemas"]["ActorKind"];
            /**
             * @description Null for `operator` and `system`.
             * @example deploy-agent
             */
            name: string | null;
        };
        /**
         * @example agent
         * @enum {string}
         */
        ActorKind: "person" | "agent" | "operator" | "system";
        /**
         * @description What an agent can be.
         * @enum {string}
         */
        AgentRole: "auditor" | "admin" | "owner";
        /** @description An app. */
        App: {
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * @description Whether anyone can sign in to it at all.
             * @example true
             */
            enabled: boolean;
            /**
             * Format: int64
             * @description How many times access to it was given, each to a person or a group. With 0, nobody can open
             *     it.
             * @example 0
             */
            grants: number;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description Where the page with a person's apps leads. Without one the app is not on that page.
             *     Not yet: it is saved, and nothing comes of it.
             * @example https://grafana.example.com/
             */
            launch_address: string | null;
            /** @example grafana-prod */
            name: string;
            oidc: components["schemas"]["Oidc"];
            /** @example Grafana */
            title: string;
            /**
             * Format: int64
             * @description Goes up with each change. Send it as `If-Match` with a change that rests on what you read.
             * @example 1
             */
            version: number;
        };
        /** @description An app, with what to enter in its own settings. */
        AppInFull: components["schemas"]["App"] & {
            /** @description What is still to be done, or to be known. */
            notes: components["schemas"]["Note"][];
            settings: components["schemas"]["Settings"];
        };
        /** @description Part of a list. */
        AppList: {
            items: components["schemas"]["App"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /**
         * @description An app to add.
         * @example {
         *       "name": "grafana-prod",
         *       "oidc": {
         *         "redirect_addresses": [
         *           "https://grafana.example.com/login/generic_oauth"
         *         ]
         *       },
         *       "title": "Grafana"
         *     }
         */
        AppToAdd: {
            /**
             * @description Where the page with a person's apps leads. Without one the app is not on that page.
             *     Not yet: it is saved, and nothing comes of it.
             */
            launch_address?: string;
            /** @description Unique among the apps, for addresses, files and commands: small letters, digits and hyphens. */
            name: string;
            oidc: components["schemas"]["OidcToAdd"];
            /** @description What people read. Without it, the name. */
            title?: string;
        };
        /**
         * @description What to change of an app.
         * @example {
         *       "oidc": {
         *         "groups_in_id_token": true
         *       },
         *       "title": "Grafana (production)"
         *     }
         */
        AppToChange: {
            /** @description With false, nobody can sign in to it, and nothing else about it is lost. */
            enabled?: boolean;
            /**
             * @description Null takes the app off the page with a person's apps.
             *     Not yet: it is saved, and nothing comes of it.
             */
            launch_address?: string | null;
            /** @description Files and commands that use the old name no longer find it. */
            name?: string;
            oidc?: components["schemas"]["OidcToChange"];
            title?: string;
        };
        /** @description Where each kind of proxy asks, at the address by which it reaches Hallkeep. */
        AsksAt: {
            /** @example /front-check/caddy */
            caddy: string;
            /**
             * @description Envoy puts the visitor's path after it.
             * @example /front-check/envoy
             */
            envoy: string;
            /** @example /front-check/nginx */
            nginx: string;
            /** @example /front-check/traefik */
            traefik: string;
        };
        /** @description What the entry is about, with the names of that time. Which of these are there depends on the kind. */
        AuditDetails: {
            accepted?: boolean;
            address?: string;
            agent?: components["schemas"]["Who"];
            /** @description What would have been right, when that is a list. */
            allowed?: string[];
            app?: components["schemas"]["Short"];
            /**
             * Format: uuid
             * @description The id of the approval, and what was answered.
             */
            approval?: string;
            approved?: boolean;
            /** @description The organization that answered an offer, and what it said. */
            by?: components["schemas"]["Short"];
            changes?: components["schemas"]["Changed"][];
            /** Format: int32 */
            count?: number;
            /**
             * Format: date-time
             * @description Until when the key was made to work.
             */
            expires_at?: string;
            file?: string;
            /** @description Who lost the role or the access. */
            from?: components["schemas"]["Holding"];
            group?: components["schemas"]["Short"];
            groups?: components["schemas"]["Short"][];
            /**
             * Format: uuid
             * @description The id of the invitation, whom it is for, and what comes with it.
             */
            invitation?: string;
            /**
             * Format: uuid
             * @description The id of the key.
             */
            key?: string;
            /** @description Who was put in the group or taken out of it, whose membership ended, or who it is about. */
            member?: components["schemas"]["Who"];
            organization?: components["schemas"]["Short"];
            /** @description Who the link was made for. */
            owner?: components["schemas"]["Who"];
            /**
             * Format: uuid
             * @description The id of the plan, and the name of its file.
             */
            plan?: string;
            /** @description Why the app was refused. */
            reason?: string;
            /**
             * @description The role inside Hallkeep that was given or taken, or that the new agent or the invitation
             *     has. For what is done with an app's own roles, the name of that role.
             * @example admin
             */
            role?: string;
            /** @description Those that the member had until then. */
            roles?: components["schemas"]["Role"][];
            /** @description What the app asked to be told of the person. */
            scopes?: string[];
            /** @description What the app sent that was wrong. It is cut, and never a secret, a code or a token. */
            sent?: string | null;
            /**
             * Format: uuid
             * @description The sign-in that a wrong request was about, as the app knows it: `sid` in its tokens.
             */
            sign_in?: string | null;
            /** @description Who was given the role or the access. */
            to?: components["schemas"]["Holding"];
            /**
             * @description What was tried too often, and how many of the tries were not looked at.
             * @example password
             */
            what?: string;
            /**
             * @description What was wrong with what an app sent, or why nobody was signed in.
             * @example redirect_address
             */
            why?: string;
            /** @description What it asked for and was not told: `email`, when the person has shown no address to be theirs. */
            without?: string[];
        };
        /**
         * @description Something that happened.
         * @example {
         *       "actor": {
         *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f",
         *         "kind": "agent",
         *         "name": "deploy-agent"
         *       },
         *       "approval": null,
         *       "at": "2027-01-10T09:30:00Z",
         *       "details": {
         *         "app": {
         *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d60",
         *           "name": "grafana-prod",
         *           "title": "Grafana"
         *         }
         *       },
         *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
         *       "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
         *       "kind": "app_added",
         *       "plan": null,
         *       "reference": null,
         *       "sentence": "deploy-agent added the app Grafana."
         *     }
         */
        AuditEntry: {
            /** @description Who did it, with the name they had then. */
            actor: components["schemas"]["Actor"];
            /**
             * Format: uuid
             * @description The approval that a person gave for it.
             * @example null
             */
            approval: string | null;
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            at: string;
            details: components["schemas"]["AuditDetails"];
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * Format: uuid
             * @description The key that the agent used. The list of keys says who made it.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61
             */
            key: string | null;
            /**
             * @description A kind never changes its name, so programs can decide by it. Later versions add others.
             * @example app_added
             * @enum {string}
             */
            kind: "session_started" | "session_stepped_up" | "session_ended" | "sign_in_refused" | "passkey_added" | "organization_made" | "recovery_link_made" | "app_opened" | "app_refused" | "app_request_refused" | "role_given" | "role_taken" | "membership_ended" | "group_added" | "group_removed" | "group_member_added" | "group_member_removed" | "app_added" | "app_changed" | "app_removed" | "app_secret_made" | "access_given" | "access_taken" | "agent_added" | "key_made" | "key_ended" | "ring_key_added" | "signing_key_added" | "signing_key_activated" | "signing_key_retired" | "signing_key_removed" | "tries_refused" | "app_signed_out" | "refresh_replayed" | "sign_out_not_told" | "passkey_removed" | "password_set" | "password_removed" | "second_step_set" | "second_step_removed" | "recovery_codes_made" | "recovery_started" | "recovered" | "invitation_made" | "invitation_ended" | "invitation_accepted" | "member_changed" | "address_vouched" | "mail_settings_changed" | "mail_settings_removed" | "organization_changed" | "sign_in_rules_changed" | "group_changed" | "app_role_added" | "app_role_changed" | "app_role_removed" | "app_offered" | "app_offer_answered" | "app_closed_to" | "front_check_added" | "front_check_changed" | "proxy_key_made" | "front_check_ended" | "plan_applied" | "approval_asked" | "approval_answered" | "agent_ended";
            /**
             * Format: uuid
             * @description The plan that this was a part of.
             * @example null
             */
            plan: string | null;
            /**
             * @description What a person was shown to quote, when something went wrong for them.
             * @example null
             */
            reference: string | null;
            /**
             * @description What happened, for people to read. The words can change.
             * @example deploy-agent added the app Grafana.
             */
            sentence: string;
        };
        /** @description Part of a list. */
        AuditEntryList: {
            items: components["schemas"]["AuditEntry"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @enum {string} */
        CallerKind: "agent" | "person";
        /** @description A setting as it was and as it became, as text. */
        Changed: {
            /** @example oidc.redirect_addresses */
            field: string;
            from: string;
            to: string;
        };
        /**
         * @description Every code there is. A code never changes, so programs decide by it and not by the words.
         * @enum {string}
         */
        Code: "not_signed_in" | "key_malformed" | "key_unknown" | "key_ended" | "key_expired" | "sign_in_missing" | "sign_in_method_missing" | "second_step_missing" | "person_disabled" | "request_from_elsewhere" | "not_permitted" | "role_above_own" | "last_owner" | "too_many_requests" | "route_not_found" | "method_not_allowed" | "organization_not_found" | "person_not_found" | "group_not_found" | "app_not_found" | "access_not_found" | "key_not_found" | "invitation_not_found" | "role_not_found" | "offer_not_found" | "plan_not_found" | "agent_not_found" | "approval_not_found" | "sign_in_not_found" | "content_type_wrong" | "body_too_long" | "body_unreadable" | "request_wrong" | "field_unknown" | "field_missing" | "field_twice" | "value_wrong" | "header_not_taken" | "too_much_to_read" | "name_taken" | "already_in_group" | "not_in_group" | "already_has_access" | "app_is_public" | "agent_needs_role" | "agent_has_another_role" | "outlives_own_key" | "too_many_keys" | "version_old" | "removed_meanwhile" | "idempotency_key_reused" | "made_and_removed" | "not_set_up" | "took_too_long" | "database_unavailable" | "database_busy" | "database_interrupted" | "failed" | "front_check_not_found" | "front_check_exists" | "host_taken";
        /** @description One thing that is wrong with what was sent. */
        Fault: {
            code: components["schemas"]["Code"];
            /** @description What is wrong. */
            detail: string;
            /**
             * @description Where it is: a field such as `oidc.redirect_addresses[0]`, or the name of a parameter or a
             *     header.
             * @example oidc.redirect_addresses[0]
             */
            field: string;
            /** @description What to do about it. */
            fix: string;
        };
        /** @description The front check of an app. */
        FrontCheck: {
            app: components["schemas"]["Short"];
            asks_at: components["schemas"]["AsksAt"];
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * @description Whether the proxy has to show a key.
             * @example true
             */
            has_proxy_key: boolean;
            /**
             * @description Where people open the app. Its proxy asks for this host and no other.
             * @example wiki.example.com
             */
            host: string;
            /** @description What is still to be done, or to be known. */
            notes: components["schemas"]["Note"][];
            /**
             * @description The proxy sends everything under this path to Hallkeep, without asking, and nothing of it to the
             *     app.
             * @example /_hallkeep/
             */
            own_path: string;
            /**
             * @description What the proxy shows as `Hallkeep-Proxy-Key`. Only in the answer that made it. After that it is
             *     null, and `notes` says how to get another.
             * @example hk_proxy_...
             */
            proxy_key: string | null;
            /**
             * @description From where the proxy has to ask. Empty when that does not matter.
             * @example [
             *       "192.0.2.0/24"
             *     ]
             */
            proxy_networks: string[];
            /**
             * @description Whether a request is refused that arrives with one of the headers in which Hallkeep says who
             *     someone is. The proxy ought to have removed it.
             * @example true
             */
            refuse_sent_headers: boolean;
            /**
             * Format: int64
             * @description The app's: it goes up with each change of either. Send it as `If-Match` with a change that rests
             *     on what you read.
             * @example 2
             */
            version: number;
        };
        /**
         * @description A front check to add.
         * @example {
         *       "host": "wiki.example.com"
         *     }
         */
        FrontCheckToAdd: {
            /**
             * @description Where people open the app, without `https://`, and with its port when that is not the usual
             *     one. Give each app a name of its own: a browser sends cookies to every port of a name.
             */
            host: string;
            /** @description Whether the proxy has to show a key, which the answer has. Without this, true. */
            proxy_key?: boolean;
            /**
             * @description From where the proxy has to ask, such as `192.0.2.0/24`. Next to a key it is one more thing that
             *     has to be right. Alone it trusts everything that can connect from there.
             */
            proxy_networks?: string[];
            /**
             * @description Whether a request is refused that arrives with one of Hallkeep's own headers. Without this,
             *     true.
             */
            refuse_sent_headers?: boolean;
        };
        /**
         * @description What to change of a front check.
         * @example {
         *       "proxy_networks": [
         *         "192.0.2.0/24"
         *       ]
         *     }
         */
        FrontCheckToChange: {
            host?: string;
            /** @description All of them: a proxy that asks from elsewhere is refused at once. */
            proxy_networks?: string[];
            refuse_sent_headers?: boolean;
        };
        /** @description A group. */
        Group: {
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * @description What another system calls it.
             * @example null
             */
            external_id: string | null;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @example staff */
            name: string;
            /** @example Staff */
            title: string;
        };
        /** @description Part of a list. */
        GroupList: {
            items: components["schemas"]["Group"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /**
         * @description A group to add.
         * @example {
         *       "name": "staff",
         *       "title": "Staff"
         *     }
         */
        GroupToAdd: {
            /**
             * @description Unique among the groups, for addresses, files and commands: small letters, digits and
             *     hyphens.
             */
            name: string;
            /** @description What people read. Without it, the name. */
            title?: string;
        };
        /** @description With a role it is the person, and with access it is one of the two others. */
        Holding: components["schemas"]["Who"] | {
            person: components["schemas"]["Who"];
        } | {
            group: components["schemas"]["Short"];
        } | components["schemas"]["Short"];
        /** @description A key, without the secret itself. */
        Key: {
            agent: components["schemas"]["Who"];
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * Format: date-time
             * @example null
             */
            ended_at: string | null;
            /**
             * Format: date-time
             * @example 2027-04-10T09:30:00Z
             */
            expires_at: string;
            /**
             * Format: uuid
             * @description It names the key, and opens nothing.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * Format: date-time
             * @description To within a few minutes. Null when it was never used.
             * @example null
             */
            last_used_at: string | null;
            /** @description Who made it, as they are called now. */
            made_by: components["schemas"]["Actor"];
            role: components["schemas"]["Role"];
            state: components["schemas"]["KeyState"];
        };
        /** @description Part of a list. */
        KeyList: {
            items: components["schemas"]["Key"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description A key that was just made. */
        KeyMade: components["schemas"]["Key"] & {
            notes: components["schemas"]["Note"][];
            /**
             * @description The key itself, for `Authorization: Bearer`. Only in the answer that made it. When the same
             *     request made it before, this is null.
             * @example hk_key_...
             */
            secret: string | null;
        };
        /**
         * @example works
         * @enum {string}
         */
        KeyState: "works" | "ended" | "expired";
        /**
         * @description A key to make.
         * @example {
         *       "agent": "deploy-agent",
         *       "expires_in_days": 90,
         *       "role": "admin"
         *     }
         */
        KeyToAdd: {
            /** @description The short name of the agent that will use it. One that is not there yet is made. */
            agent: string;
            /**
             * Format: int32
             * @description How long it works. Without this it is 90 days, or as long as the key that makes it when that
             *     is shorter.
             */
            expires_in_days?: number;
            /**
             * @description `auditor` reads everything, `admin` changes everything but who is an owner. A new agent needs
             *     one. An agent that is there keeps the one it has.
             */
            role?: components["schemas"]["AgentRole"];
        };
        /** @description Who is calling. */
        Me: {
            kind: components["schemas"]["CallerKind"];
            /**
             * @description Where they can call something. Its `id` or its `name` goes in the address of every other
             *     route.
             */
            organizations: components["schemas"]["MyOrganization"][];
        };
        /**
         * @description Someone to put in a group.
         * @example {
         *       "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
         *     }
         */
        MemberToAdd: {
            /**
             * Format: uuid
             * @description The person's id, from the list of people.
             */
            person: string;
        };
        /** @description An organization, and the caller in it. */
        MyOrganization: {
            /**
             * Format: uuid
             * @description The caller's own id here: that of the agent, or of the person's place in the organization.
             *     Null when `role` is.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f
             */
            caller_id: string | null;
            /**
             * @description What the caller is called here.
             * @example deploy-agent
             */
            caller_name: string | null;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @example northwind */
            name: string;
            notes: components["schemas"]["Note"][];
            /**
             * @description What the role allows. Each route says which one it needs.
             * @example [
             *       "read",
             *       "manage_apps"
             *     ]
             */
            permissions: ("read" | "read_audit_log" | "start_recovery" | "change_organization" | "manage_people" | "manage_groups" | "manage_apps" | "manage_access" | "manage_agents")[];
            role: components["schemas"]["Role"] | null;
            /** @example Northwind Dental */
            title: string;
        };
        /**
         * @description Something to know about the answer, with what to do about it.
         * @example {
         *       "code": "nobody_has_access",
         *       "detail": "Nobody can open this app yet.",
         *       "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
         *     }
         */
        Note: {
            /** @description It never changes, so programs can decide by it. */
            code: string;
            detail: string;
            fix: string;
        };
        /** @description How an app is connected with OpenID Connect. */
        Oidc: {
            /** @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e */
            client_id: string;
            /**
             * @description Whether the ID token names the person's groups and roles too, for an app that reads them only
             *     there.
             * @example false
             */
            groups_in_id_token: boolean;
            /**
             * @description Where people may be sent after they signed out.
             * @example []
             */
            logout_addresses: string[];
            /**
             * @description Whether the app gets a refresh token when it asks for one (`offline_access`).
             *     Not yet: it is saved, and nothing comes of it.
             * @example false
             */
            offline_access: boolean;
            /**
             * @description Whether that token goes on working when the person signs out of Hallkeep.
             *     Not yet: it is saved, and nothing comes of it.
             * @example false
             */
            outlasts_sign_out: boolean;
            /** @example true */
            pkce_required: boolean;
            /**
             * @description Whether the app cannot keep a secret, as in a browser or on a phone, and so has none.
             * @example false
             */
            public: boolean;
            /**
             * @description Where people may be sent after they signed in. Compared exactly.
             * @example [
             *       "https://grafana.example.com/login/generic_oauth"
             *     ]
             */
            redirect_addresses: string[];
            /**
             * @description Where the app is told that someone signed out, without their browser (back-channel logout).
             *     Not yet: it is saved, and nothing comes of it.
             * @example null
             */
            tell_sign_out_address: string | null;
        };
        /** @description How to connect it. */
        OidcToAdd: {
            /**
             * @description Whether the ID token names the person's groups and roles too, for an app that reads them only
             *     there. Without this, false.
             */
            groups_in_id_token?: boolean;
            /** @description Where people may be sent after they signed out. */
            logout_addresses?: string[];
            /**
             * @description Whether it gets a refresh token when it asks for one. Without this, false.
             *     Not yet: it is saved, and nothing comes of it.
             */
            offline_access?: boolean;
            /**
             * @description Whether that token goes on working when the person signs out of Hallkeep. Without this,
             *     false.
             *     Not yet: it is saved, and nothing comes of it.
             */
            outlasts_sign_out?: boolean;
            /** @description Turn it off only for an app that cannot do PKCE. Without this, true. */
            pkce_required?: boolean;
            /**
             * @description Whether the app cannot keep a secret, as in a browser or on a phone. It then gets none, and
             *     has to use PKCE. Without this, false.
             */
            public?: boolean;
            /**
             * @description Where people may be sent after they signed in, which the app's documentation calls its
             *     redirect URI or callback URL. Compared exactly. `https`, or `http` on the same machine.
             */
            redirect_addresses: string[];
            /**
             * @description Where it is told that someone signed out, which its documentation calls back-channel logout.
             *     Not yet: it is saved, and nothing comes of it.
             */
            tell_sign_out_address?: string;
        };
        /** @description What to change of its connection. */
        OidcToChange: {
            groups_in_id_token?: boolean;
            /** @description All of them. */
            logout_addresses?: string[];
            /** @description Not yet: it is saved, and nothing comes of it. */
            offline_access?: boolean;
            /** @description Not yet: it is saved, and nothing comes of it. */
            outlasts_sign_out?: boolean;
            pkce_required?: boolean;
            /** @description All of them: those that are left out stop working. */
            redirect_addresses?: string[];
            /**
             * @description With null it is no longer told.
             *     Not yet: it is saved, and nothing comes of it.
             */
            tell_sign_out_address?: string | null;
        };
        /** @description A person, as this organization knows them. */
        Person: {
            /**
             * @description The email address the organization wrote down.
             * @example robin@example.com
             */
            address: string;
            /**
             * Format: date-time
             * @description When they left. Null while they belong here.
             * @example null
             */
            ended_at: string | null;
            /**
             * @description What another system calls them.
             * @example e-1042
             */
            external_id: string | null;
            groups: components["schemas"]["Short"][];
            /**
             * Format: uuid
             * @description Of their place in this organization. Everything here that asks for a person takes it.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            joined_at: string;
            /** @example Robin Vega */
            name: string;
            /** @description Inside Hallkeep. What they are in an app is in the access they were given. */
            roles: components["schemas"]["Role"][];
        };
        /** @description Part of a list. */
        PersonList: {
            items: components["schemas"]["Person"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /**
         * Problem
         * @description An error, as `application/problem+json`. Decide by `code`. `fix` says what to do.
         * @example {
         *       "code": "request_wrong",
         *       "detail": "One thing is wrong with it, and nothing was changed.",
         *       "faults": [
         *         {
         *           "code": "value_wrong",
         *           "detail": "This begins with http://, so a code sent there could be read on the way.",
         *           "field": "oidc.redirect_addresses[0]",
         *           "fix": "Give an address that begins with https://."
         *         }
         *       ],
         *       "field": "oidc.redirect_addresses[0]",
         *       "fix": "Give an address that begins with https://.",
         *       "reference": "7F3K-20QX",
         *       "status": 422,
         *       "title": "The request cannot be taken as it is",
         *       "type": "about:blank"
         *     }
         */
        Problem: {
            code: components["schemas"]["Code"];
            /** @description What is wrong this time. */
            detail: string;
            /** @description Everything that is wrong with what was sent, all at once, up to 20 things. */
            faults?: components["schemas"]["Fault"][];
            /** @description The one field that is wrong. When there are several, look in `faults`. */
            field?: string;
            /** @description What to do about it. */
            fix: string;
            /** @description Finds the line in Hallkeep's log. */
            reference?: string;
            /**
             * Format: int32
             * @description The status of the answer.
             */
            status: number;
            /** @description The same for every problem with this code. */
            title: string;
            type: string;
        };
        /**
         * @description A role inside Hallkeep.
         * @example admin
         * @enum {string}
         */
        Role: "member" | "auditor" | "helper" | "admin" | "owner";
        /**
         * @description What the app's own settings page asks for. Many apps need only `issuer`, `client_id` and
         *     `client_secret`, and find the rest themselves.
         */
        Settings: {
            /** @example https://login.example.com/oauth/authorize */
            authorization_address: string;
            /**
             * @description How the app proves itself: with its secret, by either of the two usual ways, or not at all.
             * @example [
             *       "client_secret_basic",
             *       "client_secret_post"
             *     ]
             */
            client_authentication: string[];
            /** @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e */
            client_id: string;
            /**
             * @description Only in the answer that made it. After that it is null, and `notes` says how to get another.
             * @example hk_app_...
             */
            client_secret: string | null;
            /** @example https://login.example.com/.well-known/openid-configuration */
            discovery_address: string;
            /** @example https://login.example.com */
            issuer: string;
            /** @example https://login.example.com/oauth/keys */
            keys_address: string;
            /** @example S256 */
            pkce_method: string;
            /** @example code */
            response_type: string;
            /**
             * @description The first is always needed. With `groups` or `roles` the app is told those of the person.
             * @example [
             *       "openid",
             *       "profile",
             *       "email",
             *       "groups",
             *       "roles"
             *     ]
             */
            scopes: string[];
            /** @example https://login.example.com/oauth/sign-out */
            sign_out_address: string;
            /** @example https://login.example.com/oauth/token */
            token_address: string;
            /** @example https://login.example.com/oauth/userinfo */
            userinfo_address: string;
        };
        /** @description Something that is named by an id, by a short name, and by a title for people to read. */
        Short: {
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @example staff */
            name: string;
            /** @example Staff */
            title: string;
        };
        /** @description A person or an agent. A person's id is that of their place in this organization. */
        Who: {
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @example Robin Vega */
            name: string;
        };
    };
    responses: {
        /**
         * @description Something was not done.
         *
         *     | code | status | |
         *     |---|---|---|
         *     | `not_signed_in` | 401 | Nobody is signed in |
         *     | `key_malformed` | 401 | That is not a whole key |
         *     | `key_unknown` | 401 | There is no such key |
         *     | `key_ended` | 401 | The key was ended |
         *     | `key_expired` | 401 | The key has expired |
         *     | `sign_in_missing` | 401 | The session is over |
         *     | `sign_in_method_missing` | 403 | The organization asks for another way to sign in |
         *     | `second_step_missing` | 403 | The organization asks for a second step |
         *     | `person_disabled` | 403 | This person's sign-in is turned off |
         *     | `request_from_elsewhere` | 403 | This did not come from Hallkeep's own page |
         *     | `not_permitted` | 403 | The caller's role does not allow this |
         *     | `role_above_own` | 403 | This is about a role above the caller's |
         *     | `last_owner` | 409 | An organization always has an owner |
         *     | `too_many_requests` | 429 | Too many requests |
         *     | `route_not_found` | 404 | The API has no such address |
         *     | `method_not_allowed` | 405 | This address does not take that method |
         *     | `organization_not_found` | 404 | There is no such organization here |
         *     | `person_not_found` | 404 | There is no such person here |
         *     | `group_not_found` | 404 | There is no such group here |
         *     | `app_not_found` | 404 | There is no such app here |
         *     | `access_not_found` | 404 | There is no such access here |
         *     | `key_not_found` | 404 | There is no such key here |
         *     | `invitation_not_found` | 404 | There is no such invitation here |
         *     | `role_not_found` | 404 | The app has no such role |
         *     | `offer_not_found` | 404 | There is no such offer here |
         *     | `plan_not_found` | 404 | There is no such plan here |
         *     | `agent_not_found` | 404 | There is no such agent here |
         *     | `approval_not_found` | 404 | There is no such approval here |
         *     | `sign_in_not_found` | 404 | There is no such sign-in here |
         *     | `content_type_wrong` | 415 | The body has to be JSON |
         *     | `body_too_long` | 413 | The body is too long |
         *     | `body_unreadable` | 400 | The body is not JSON |
         *     | `request_wrong` | 422 | The request cannot be taken as it is |
         *     | `field_unknown` | 422 | There is no such field |
         *     | `field_missing` | 422 | A field is missing |
         *     | `field_twice` | 422 | A field was sent twice |
         *     | `value_wrong` | 422 | A value cannot be taken |
         *     | `header_not_taken` | 422 | The header means nothing here |
         *     | `too_much_to_read` | 422 | This would take too long to find |
         *     | `name_taken` | 409 | The name is in use |
         *     | `already_in_group` | 409 | The person is in the group already |
         *     | `not_in_group` | 404 | The person is not in the group |
         *     | `already_has_access` | 409 | The access was given before |
         *     | `app_is_public` | 409 | The app has no secret |
         *     | `agent_needs_role` | 422 | A new agent needs a role |
         *     | `agent_has_another_role` | 409 | The agent has another role |
         *     | `outlives_own_key` | 403 | The key would outlive the caller's own |
         *     | `too_many_keys` | 409 | There are too many keys that work |
         *     | `version_old` | 412 | It was changed since you read it |
         *     | `removed_meanwhile` | 409 | Something this names was removed a moment ago |
         *     | `idempotency_key_reused` | 409 | The Idempotency-Key was used for something else |
         *     | `made_and_removed` | 409 | This was done before, and what it made was removed since |
         *     | `not_set_up` | 503 | Hallkeep is not set up yet |
         *     | `took_too_long` | 503 | Hallkeep could not answer in time |
         *     | `database_unavailable` | 503 | The database cannot be reached |
         *     | `database_busy` | 503 | Hallkeep is doing as much as it can |
         *     | `database_interrupted` | 503 | The database went away in the middle |
         *     | `failed` | 500 | Something went wrong in Hallkeep |
         *     | `front_check_not_found` | 404 | The app has no front check |
         *     | `front_check_exists` | 409 | The app has a front check |
         *     | `host_taken` | 409 | The host is in use |
         */
        Problem: {
            headers: {
                /**
                 * @description After how many seconds to try again, where waiting helps.
                 * @example 1
                 */
                "Retry-After"?: number;
                [name: string]: unknown;
            };
            content: {
                /**
                 * @example {
                 *       "code": "request_wrong",
                 *       "detail": "One thing is wrong with it, and nothing was changed.",
                 *       "faults": [
                 *         {
                 *           "code": "value_wrong",
                 *           "detail": "This begins with http://, so a code sent there could be read on the way.",
                 *           "field": "oidc.redirect_addresses[0]",
                 *           "fix": "Give an address that begins with https://."
                 *         }
                 *       ],
                 *       "field": "oidc.redirect_addresses[0]",
                 *       "fix": "Give an address that begins with https://.",
                 *       "reference": "7F3K-20QX",
                 *       "status": 422,
                 *       "title": "The request cannot be taken as it is",
                 *       "type": "about:blank"
                 *     }
                 */
                "application/problem+json": components["schemas"]["Problem"];
            };
        };
    };
    parameters: never;
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    whoami: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "kind": "agent",
                     *       "organizations": [
                     *         {
                     *           "caller_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f",
                     *           "caller_name": "deploy-agent",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "northwind",
                     *           "notes": [
                     *             {
                     *               "code": "nobody_has_access",
                     *               "detail": "Nobody can open this app yet.",
                     *               "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *             }
                     *           ],
                     *           "permissions": [
                     *             "read"
                     *           ],
                     *           "role": "admin",
                     *           "title": "Northwind Dental"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["Me"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_organization: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "staff",
                     *       "title": "Staff"
                     *     }
                     */
                    "application/json": components["schemas"]["Short"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_access: {
        parameters: {
            query?: {
                /**
                 * @description Only to this app. Its id or its short name.
                 * @example grafana-prod
                 */
                app?: string;
                /**
                 * @description Only what was given to this person directly, and not to their groups. Their id.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                person?: string;
                /**
                 * @description Only what was given to this group. Its id or its short name.
                 * @example staff
                 */
                group?: string;
                /**
                 * @description How many to give, from 1 to 200. Without it, 50.
                 * @example 50
                 */
                limit?: number;
                /**
                 * @description Where to go on: `next` of the answer before, just as it is. Without it, the list begins at its beginning.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                after?: string;
            };
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "app": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "staff",
                     *             "title": "Staff"
                     *           },
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "group": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "staff",
                     *             "title": "Staff"
                     *           },
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "person": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "role": null
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["AccessList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    grant_access: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description Up to 200 letters, digits or signs, new for each new thing. Sending the same request again with the same key within a day creates nothing more, and answers with what was created, the header `Idempotent-Replay: true`, and no secret.
                 * @example 6f1c1f9e-2f0b-4a53-9a52-0a4c8f3b7a11
                 */
                "Idempotency-Key"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "app": "grafana-prod",
                 *       "group": "staff"
                 *     }
                 */
                "application/json": components["schemas"]["AccessToGrant"];
            };
        };
        responses: {
            /** @description The same request created it before. Nothing was done this time. */
            200: {
                headers: {
                    /**
                     * @description Says that this was done before.
                     * @example true
                     */
                    "Idempotent-Replay": "true";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "group": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "person": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "role": null
                     *     }
                     */
                    "application/json": components["schemas"]["Access"];
                };
            };
            /** @description It was created. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "group": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "person": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "role": null
                     *     }
                     */
                    "application/json": components["schemas"]["Access"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_access: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of the access, from the list of access. */
                access: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "group": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "person": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "role": null
                     *     }
                     */
                    "application/json": components["schemas"]["Access"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_apps: {
        parameters: {
            query?: {
                /**
                 * @description Only what is called something like this. Every word has to be somewhere in the short name or the title, in capitals or not.
                 * @example graf
                 */
                search?: string;
                /**
                 * @description How many to give, from 1 to 200. Without it, 50.
                 * @example 50
                 */
                limit?: number;
                /**
                 * @description Where to go on: `next` of the answer before, just as it is. Without it, the list begins at its beginning.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                after?: string;
            };
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "enabled": true,
                     *           "grants": 0,
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "launch_address": "https://grafana.example.com/",
                     *           "name": "grafana-prod",
                     *           "oidc": {
                     *             "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "groups_in_id_token": false,
                     *             "logout_addresses": [],
                     *             "offline_access": false,
                     *             "outlasts_sign_out": false,
                     *             "pkce_required": true,
                     *             "public": false,
                     *             "redirect_addresses": [
                     *               "https://grafana.example.com/login/generic_oauth"
                     *             ],
                     *             "tell_sign_out_address": null
                     *           },
                     *           "title": "Grafana",
                     *           "version": 1
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["AppList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    add_app: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description Up to 200 letters, digits or signs, new for each new thing. Sending the same request again with the same key within a day creates nothing more, and answers with what was created, the header `Idempotent-Replay: true`, and no secret.
                 * @example 6f1c1f9e-2f0b-4a53-9a52-0a4c8f3b7a11
                 */
                "Idempotency-Key"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "name": "grafana-prod",
                 *       "oidc": {
                 *         "redirect_addresses": [
                 *           "https://grafana.example.com/login/generic_oauth"
                 *         ]
                 *       },
                 *       "title": "Grafana"
                 *     }
                 */
                "application/json": components["schemas"]["AppToAdd"];
            };
        };
        responses: {
            /** @description The same request created it before. Nothing was done this time. */
            200: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    /**
                     * @description Says that this was done before.
                     * @example true
                     */
                    "Idempotent-Replay": "true";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "enabled": true,
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "settings": {
                     *         "authorization_address": "https://login.example.com/oauth/authorize",
                     *         "client_authentication": [
                     *           "client_secret_basic",
                     *           "client_secret_post"
                     *         ],
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "client_secret": "hk_app_...",
                     *         "discovery_address": "https://login.example.com/.well-known/openid-configuration",
                     *         "issuer": "https://login.example.com",
                     *         "keys_address": "https://login.example.com/oauth/keys",
                     *         "pkce_method": "S256",
                     *         "response_type": "code",
                     *         "scopes": [
                     *           "openid",
                     *           "profile",
                     *           "email",
                     *           "groups",
                     *           "roles"
                     *         ],
                     *         "sign_out_address": "https://login.example.com/oauth/sign-out",
                     *         "token_address": "https://login.example.com/oauth/token",
                     *         "userinfo_address": "https://login.example.com/oauth/userinfo"
                     *       },
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppInFull"];
                };
            };
            /** @description It was created. */
            201: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "enabled": true,
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "settings": {
                     *         "authorization_address": "https://login.example.com/oauth/authorize",
                     *         "client_authentication": [
                     *           "client_secret_basic",
                     *           "client_secret_post"
                     *         ],
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "client_secret": "hk_app_...",
                     *         "discovery_address": "https://login.example.com/.well-known/openid-configuration",
                     *         "issuer": "https://login.example.com",
                     *         "keys_address": "https://login.example.com/oauth/keys",
                     *         "pkce_method": "S256",
                     *         "response_type": "code",
                     *         "scopes": [
                     *           "openid",
                     *           "profile",
                     *           "email",
                     *           "groups",
                     *           "roles"
                     *         ],
                     *         "sign_out_address": "https://login.example.com/oauth/sign-out",
                     *         "token_address": "https://login.example.com/oauth/token",
                     *         "userinfo_address": "https://login.example.com/oauth/userinfo"
                     *       },
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppInFull"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_app: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "enabled": true,
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "settings": {
                     *         "authorization_address": "https://login.example.com/oauth/authorize",
                     *         "client_authentication": [
                     *           "client_secret_basic",
                     *           "client_secret_post"
                     *         ],
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "client_secret": "hk_app_...",
                     *         "discovery_address": "https://login.example.com/.well-known/openid-configuration",
                     *         "issuer": "https://login.example.com",
                     *         "keys_address": "https://login.example.com/oauth/keys",
                     *         "pkce_method": "S256",
                     *         "response_type": "code",
                     *         "scopes": [
                     *           "openid",
                     *           "profile",
                     *           "email",
                     *           "groups",
                     *           "roles"
                     *         ],
                     *         "sign_out_address": "https://login.example.com/oauth/sign-out",
                     *         "token_address": "https://login.example.com/oauth/token",
                     *         "userinfo_address": "https://login.example.com/oauth/userinfo"
                     *       },
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppInFull"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_app: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description The `version` that you read, in quotes, as `ETag` has it. When it has been changed since, nothing happens and the answer is `version_old`.
                 * @example "3"
                 */
                "If-Match"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "enabled": true,
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["App"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_app: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description The `version` that you read, in quotes, as `ETag` has it. When it has been changed since, nothing happens and the answer is `version_old`.
                 * @example "3"
                 */
                "If-Match"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "oidc": {
                 *         "groups_in_id_token": true
                 *       },
                 *       "title": "Grafana (production)"
                 *     }
                 */
                "application/json": components["schemas"]["AppToChange"];
            };
        };
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "enabled": true,
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "settings": {
                     *         "authorization_address": "https://login.example.com/oauth/authorize",
                     *         "client_authentication": [
                     *           "client_secret_basic",
                     *           "client_secret_post"
                     *         ],
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "client_secret": "hk_app_...",
                     *         "discovery_address": "https://login.example.com/.well-known/openid-configuration",
                     *         "issuer": "https://login.example.com",
                     *         "keys_address": "https://login.example.com/oauth/keys",
                     *         "pkce_method": "S256",
                     *         "response_type": "code",
                     *         "scopes": [
                     *           "openid",
                     *           "profile",
                     *           "email",
                     *           "groups",
                     *           "roles"
                     *         ],
                     *         "sign_out_address": "https://login.example.com/oauth/sign-out",
                     *         "token_address": "https://login.example.com/oauth/token",
                     *         "userinfo_address": "https://login.example.com/oauth/userinfo"
                     *       },
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppInFull"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_front_check: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "asks_at": {
                     *         "caddy": "/front-check/caddy",
                     *         "envoy": "/front-check/envoy",
                     *         "nginx": "/front-check/nginx",
                     *         "traefik": "/front-check/traefik"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "has_proxy_key": true,
                     *       "host": "wiki.example.com",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "own_path": "/_hallkeep/",
                     *       "proxy_key": "hk_proxy_...",
                     *       "proxy_networks": [
                     *         "192.0.2.0/24"
                     *       ],
                     *       "refuse_sent_headers": true,
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["FrontCheck"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    add_front_check: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description Up to 200 letters, digits or signs, new for each new thing. Sending the same request again with the same key within a day creates nothing more, and answers with what was created, the header `Idempotent-Replay: true`, and no secret.
                 * @example 6f1c1f9e-2f0b-4a53-9a52-0a4c8f3b7a11
                 */
                "Idempotency-Key"?: string;
                /**
                 * @description The `version` that you read, in quotes, as `ETag` has it. When it has been changed since, nothing happens and the answer is `version_old`.
                 * @example "3"
                 */
                "If-Match"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "host": "wiki.example.com"
                 *     }
                 */
                "application/json": components["schemas"]["FrontCheckToAdd"];
            };
        };
        responses: {
            /** @description The same request created it before. Nothing was done this time. */
            200: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    /**
                     * @description Says that this was done before.
                     * @example true
                     */
                    "Idempotent-Replay": "true";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "asks_at": {
                     *         "caddy": "/front-check/caddy",
                     *         "envoy": "/front-check/envoy",
                     *         "nginx": "/front-check/nginx",
                     *         "traefik": "/front-check/traefik"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "has_proxy_key": true,
                     *       "host": "wiki.example.com",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "own_path": "/_hallkeep/",
                     *       "proxy_key": "hk_proxy_...",
                     *       "proxy_networks": [
                     *         "192.0.2.0/24"
                     *       ],
                     *       "refuse_sent_headers": true,
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["FrontCheck"];
                };
            };
            /** @description It was created. */
            201: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "asks_at": {
                     *         "caddy": "/front-check/caddy",
                     *         "envoy": "/front-check/envoy",
                     *         "nginx": "/front-check/nginx",
                     *         "traefik": "/front-check/traefik"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "has_proxy_key": true,
                     *       "host": "wiki.example.com",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "own_path": "/_hallkeep/",
                     *       "proxy_key": "hk_proxy_...",
                     *       "proxy_networks": [
                     *         "192.0.2.0/24"
                     *       ],
                     *       "refuse_sent_headers": true,
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["FrontCheck"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    end_front_check: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description The `version` that you read, in quotes, as `ETag` has it. When it has been changed since, nothing happens and the answer is `version_old`.
                 * @example "3"
                 */
                "If-Match"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "asks_at": {
                     *         "caddy": "/front-check/caddy",
                     *         "envoy": "/front-check/envoy",
                     *         "nginx": "/front-check/nginx",
                     *         "traefik": "/front-check/traefik"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "has_proxy_key": true,
                     *       "host": "wiki.example.com",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "own_path": "/_hallkeep/",
                     *       "proxy_key": "hk_proxy_...",
                     *       "proxy_networks": [
                     *         "192.0.2.0/24"
                     *       ],
                     *       "refuse_sent_headers": true,
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["FrontCheck"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_front_check: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description The `version` that you read, in quotes, as `ETag` has it. When it has been changed since, nothing happens and the answer is `version_old`.
                 * @example "3"
                 */
                "If-Match"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "proxy_networks": [
                 *         "192.0.2.0/24"
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["FrontCheckToChange"];
            };
        };
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "asks_at": {
                     *         "caddy": "/front-check/caddy",
                     *         "envoy": "/front-check/envoy",
                     *         "nginx": "/front-check/nginx",
                     *         "traefik": "/front-check/traefik"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "has_proxy_key": true,
                     *       "host": "wiki.example.com",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "own_path": "/_hallkeep/",
                     *       "proxy_key": "hk_proxy_...",
                     *       "proxy_networks": [
                     *         "192.0.2.0/24"
                     *       ],
                     *       "refuse_sent_headers": true,
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["FrontCheck"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    new_proxy_key: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description The `version` that you read, in quotes, as `ETag` has it. When it has been changed since, nothing happens and the answer is `version_old`.
                 * @example "3"
                 */
                "If-Match"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "asks_at": {
                     *         "caddy": "/front-check/caddy",
                     *         "envoy": "/front-check/envoy",
                     *         "nginx": "/front-check/nginx",
                     *         "traefik": "/front-check/traefik"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "has_proxy_key": true,
                     *       "host": "wiki.example.com",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "own_path": "/_hallkeep/",
                     *       "proxy_key": "hk_proxy_...",
                     *       "proxy_networks": [
                     *         "192.0.2.0/24"
                     *       ],
                     *       "refuse_sent_headers": true,
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["FrontCheck"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    new_app_secret: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description The `version` that you read, in quotes, as `ETag` has it. When it has been changed since, nothing happens and the answer is `version_old`.
                 * @example "3"
                 */
                "If-Match"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    /**
                     * @description The `version` in the answer, in quotes, for `If-Match`.
                     * @example "3"
                     */
                    ETag: string;
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "enabled": true,
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "settings": {
                     *         "authorization_address": "https://login.example.com/oauth/authorize",
                     *         "client_authentication": [
                     *           "client_secret_basic",
                     *           "client_secret_post"
                     *         ],
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "client_secret": "hk_app_...",
                     *         "discovery_address": "https://login.example.com/.well-known/openid-configuration",
                     *         "issuer": "https://login.example.com",
                     *         "keys_address": "https://login.example.com/oauth/keys",
                     *         "pkce_method": "S256",
                     *         "response_type": "code",
                     *         "scopes": [
                     *           "openid",
                     *           "profile",
                     *           "email",
                     *           "groups",
                     *           "roles"
                     *         ],
                     *         "sign_out_address": "https://login.example.com/oauth/sign-out",
                     *         "token_address": "https://login.example.com/oauth/token",
                     *         "userinfo_address": "https://login.example.com/oauth/userinfo"
                     *       },
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppInFull"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_audit_log: {
        parameters: {
            query?: {
                /**
                 * @description Only this kind of entry.
                 * @example access_given
                 */
                kind?: "session_started" | "session_stepped_up" | "session_ended" | "sign_in_refused" | "passkey_added" | "organization_made" | "recovery_link_made" | "app_opened" | "app_refused" | "app_request_refused" | "role_given" | "role_taken" | "membership_ended" | "group_added" | "group_removed" | "group_member_added" | "group_member_removed" | "app_added" | "app_changed" | "app_removed" | "app_secret_made" | "access_given" | "access_taken" | "agent_added" | "key_made" | "key_ended" | "ring_key_added" | "signing_key_added" | "signing_key_activated" | "signing_key_retired" | "signing_key_removed" | "tries_refused" | "app_signed_out" | "refresh_replayed" | "sign_out_not_told" | "passkey_removed" | "password_set" | "password_removed" | "second_step_set" | "second_step_removed" | "recovery_codes_made" | "recovery_started" | "recovered" | "invitation_made" | "invitation_ended" | "invitation_accepted" | "member_changed" | "address_vouched" | "mail_settings_changed" | "mail_settings_removed" | "organization_changed" | "sign_in_rules_changed" | "group_changed" | "app_role_added" | "app_role_changed" | "app_role_removed" | "app_offered" | "app_offer_answered" | "app_closed_to" | "front_check_added" | "front_check_changed" | "proxy_key_made" | "front_check_ended" | "plan_applied" | "approval_asked" | "approval_answered" | "agent_ended";
                /**
                 * @description Only what this person or agent did. Their id.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                actor?: string;
                /**
                 * @description Only what names this app, group, person, agent or key. Its id.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                about?: string;
                /**
                 * @description Only what a person was shown this reference for, when something went wrong for them.
                 * @example 7KQ2-M4XD
                 */
                reference?: string;
                /**
                 * @description Only from this time on.
                 * @example 2027-01-10T00:00:00Z
                 */
                from?: string;
                /**
                 * @description Only before this time.
                 * @example 2027-01-11T00:00:00Z
                 */
                until?: string;
                /**
                 * @description How many to give, from 1 to 200. Without it, 50.
                 * @example 50
                 */
                limit?: number;
                /**
                 * @description Where to go on: `next` of the answer before, just as it is. Without it, the list begins at its beginning.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                after?: string;
            };
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "actor": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f",
                     *             "kind": "agent",
                     *             "name": "deploy-agent"
                     *           },
                     *           "approval": null,
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "details": {
                     *             "app": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d60",
                     *               "name": "grafana-prod",
                     *               "title": "Grafana"
                     *             }
                     *           },
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *           "kind": "app_added",
                     *           "plan": null,
                     *           "reference": null,
                     *           "sentence": "deploy-agent added the app Grafana."
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["AuditEntryList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_groups: {
        parameters: {
            query?: {
                /**
                 * @description Only what is called something like this. Every word has to be somewhere in the short name or the title, in capitals or not.
                 * @example graf
                 */
                search?: string;
                /**
                 * @description How many to give, from 1 to 200. Without it, 50.
                 * @example 50
                 */
                limit?: number;
                /**
                 * @description Where to go on: `next` of the answer before, just as it is. Without it, the list begins at its beginning.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                after?: string;
            };
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "external_id": null,
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["GroupList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    add_group: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description Up to 200 letters, digits or signs, new for each new thing. Sending the same request again with the same key within a day creates nothing more, and answers with what was created, the header `Idempotent-Replay: true`, and no secret.
                 * @example 6f1c1f9e-2f0b-4a53-9a52-0a4c8f3b7a11
                 */
                "Idempotency-Key"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "name": "staff",
                 *       "title": "Staff"
                 *     }
                 */
                "application/json": components["schemas"]["GroupToAdd"];
            };
        };
        responses: {
            /** @description The same request created it before. Nothing was done this time. */
            200: {
                headers: {
                    /**
                     * @description Says that this was done before.
                     * @example true
                     */
                    "Idempotent-Replay": "true";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "external_id": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "staff",
                     *       "title": "Staff"
                     *     }
                     */
                    "application/json": components["schemas"]["Group"];
                };
            };
            /** @description It was created. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "external_id": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "staff",
                     *       "title": "Staff"
                     *     }
                     */
                    "application/json": components["schemas"]["Group"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_group: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The group's id or its short name. */
                group: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "external_id": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "staff",
                     *       "title": "Staff"
                     *     }
                     */
                    "application/json": components["schemas"]["Group"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_group: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The group's id or its short name. */
                group: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "external_id": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "staff",
                     *       "title": "Staff"
                     *     }
                     */
                    "application/json": components["schemas"]["Group"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_group_members: {
        parameters: {
            query?: {
                /**
                 * @description How many to give, from 1 to 200. Without it, 50.
                 * @example 50
                 */
                limit?: number;
                /**
                 * @description Where to go on: `next` of the answer before, just as it is. Without it, the list begins at its beginning.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                after?: string;
            };
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The group's id or its short name. */
                group: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "address": "robin@example.com",
                     *           "ended_at": null,
                     *           "external_id": "e-1042",
                     *           "groups": [
                     *             {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "name": "staff",
                     *               "title": "Staff"
                     *             }
                     *           ],
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "joined_at": "2027-01-10T09:30:00Z",
                     *           "name": "Robin Vega",
                     *           "roles": [
                     *             "admin"
                     *           ]
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["PersonList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    add_group_member: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The group's id or its short name. */
                group: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                 *     }
                 */
                "application/json": components["schemas"]["MemberToAdd"];
            };
        };
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "address": "robin@example.com",
                     *       "ended_at": null,
                     *       "external_id": "e-1042",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "joined_at": "2027-01-10T09:30:00Z",
                     *       "name": "Robin Vega",
                     *       "roles": [
                     *         "admin"
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["Person"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_group_member: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The group's id or its short name. */
                group: string;
                /** @description The person's id, from the list of people. */
                person: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "address": "robin@example.com",
                     *       "ended_at": null,
                     *       "external_id": "e-1042",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "joined_at": "2027-01-10T09:30:00Z",
                     *       "name": "Robin Vega",
                     *       "roles": [
                     *         "admin"
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["Person"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_keys: {
        parameters: {
            query?: {
                /**
                 * @description How many to give, from 1 to 200. Without it, 50.
                 * @example 50
                 */
                limit?: number;
                /**
                 * @description Where to go on: `next` of the answer before, just as it is. Without it, the list begins at its beginning.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                after?: string;
            };
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "agent": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "ended_at": null,
                     *           "expires_at": "2027-04-10T09:30:00Z",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "last_used_at": null,
                     *           "made_by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "kind": "agent",
                     *             "name": "deploy-agent"
                     *           },
                     *           "role": "admin",
                     *           "state": "works"
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["KeyList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    add_key: {
        parameters: {
            query?: never;
            header?: {
                /**
                 * @description Up to 200 letters, digits or signs, new for each new thing. Sending the same request again with the same key within a day creates nothing more, and answers with what was created, the header `Idempotent-Replay: true`, and no secret.
                 * @example 6f1c1f9e-2f0b-4a53-9a52-0a4c8f3b7a11
                 */
                "Idempotency-Key"?: string;
            };
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "agent": "deploy-agent",
                 *       "expires_in_days": 90,
                 *       "role": "admin"
                 *     }
                 */
                "application/json": components["schemas"]["KeyToAdd"];
            };
        };
        responses: {
            /** @description The same request created it before. Nothing was done this time. */
            200: {
                headers: {
                    /**
                     * @description Says that this was done before.
                     * @example true
                     */
                    "Idempotent-Replay": "true";
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "agent": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "ended_at": null,
                     *       "expires_at": "2027-04-10T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "last_used_at": null,
                     *       "made_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "role": "admin",
                     *       "secret": "hk_key_...",
                     *       "state": "works"
                     *     }
                     */
                    "application/json": components["schemas"]["KeyMade"];
                };
            };
            /** @description It was created. */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "agent": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "ended_at": null,
                     *       "expires_at": "2027-04-10T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "last_used_at": null,
                     *       "made_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "role": "admin",
                     *       "secret": "hk_key_...",
                     *       "state": "works"
                     *     }
                     */
                    "application/json": components["schemas"]["KeyMade"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    end_key: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The key's id, from the list of keys. It is not the key itself. */
                key: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "agent": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "ended_at": null,
                     *       "expires_at": "2027-04-10T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "last_used_at": null,
                     *       "made_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "role": "admin",
                     *       "state": "works"
                     *     }
                     */
                    "application/json": components["schemas"]["Key"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_people: {
        parameters: {
            query?: {
                /**
                 * @description Only who is called something like this. Every word has to be somewhere in their name or their address, in capitals or not.
                 * @example robin
                 */
                search?: string;
                /**
                 * @description Only who has this email address, in capitals or not.
                 * @example robin@example.com
                 */
                address?: string;
                /**
                 * @description Only who is in this group. Its id or its short name.
                 * @example staff
                 */
                group?: string;
                /**
                 * @description Send true to also see those who have left.
                 * @example true
                 */
                ended?: boolean;
                /**
                 * @description How many to give, from 1 to 200. Without it, 50.
                 * @example 50
                 */
                limit?: number;
                /**
                 * @description Where to go on: `next` of the answer before, just as it is. Without it, the list begins at its beginning.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                after?: string;
            };
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "items": [
                     *         {
                     *           "address": "robin@example.com",
                     *           "ended_at": null,
                     *           "external_id": "e-1042",
                     *           "groups": [
                     *             {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "name": "staff",
                     *               "title": "Staff"
                     *             }
                     *           ],
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "joined_at": "2027-01-10T09:30:00Z",
                     *           "name": "Robin Vega",
                     *           "roles": [
                     *             "admin"
                     *           ]
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["PersonList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_person: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The person's id, from the list of people. */
                person: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description It went well. */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "address": "robin@example.com",
                     *       "ended_at": null,
                     *       "external_id": "e-1042",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "joined_at": "2027-01-10T09:30:00Z",
                     *       "name": "Robin Vega",
                     *       "roles": [
                     *         "admin"
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["Person"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
}
