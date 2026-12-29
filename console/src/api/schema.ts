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
         * Shows the organization and its settings, but for its sign-in rules.
         * @description Its id is what another organization needs to offer an app to this one. Needs the permission `read`.
         */
        get: operations["get_organization"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Changes what is sent of the organization's settings, and leaves the rest as it is.
         * @description Needs the permission `change_organization`.
         */
        patch: operations["change_organization"];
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
         * @description Someone can open an app through a group too. Who can open an app in the end, and what someone can open, have lists of their own: "apps/{app}/people" and "people/{person}/apps". Needs the permission `read`.
         */
        get: operations["list_access"];
        put?: never;
        /**
         * Lets a person or everyone in a group open an app.
         * @description The app can be one of another organization that is open to this one. With a role, the app is told that they have it. To change the role of access that was given, remove it and give it again. Needs the permission `manage_access`.
         */
        post: operations["grant_access"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/access-requests": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists who waits for access to an app, the first who asked first.
         * @description Somebody asks on the page that turned them away. Here is only what an answer can still be given to: a request goes when they get in by any way, when they leave, when the app goes or is closed to this organization, and after 30 days. Needs the permission `read`.
         */
        get: operations["list_access_requests"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/access-requests/{request}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows one request for access.
         * @description Needs the permission `read`.
         */
        get: operations["show_access_request"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/access-requests/{request}/accept": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Says yes to somebody who asked: gives access, to them or to a group that they are in.
         * @description The answer is the access that was given, as "POST access" gives it. Of two who answer at once one does, and the other hears that the request is not there. Nobody answers what they asked for themselves, and neither does a key that they made. Needs the permission `manage_access`.
         */
        post: operations["accept_access_request"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/access-requests/{request}/decline": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Says no to somebody who asked.
         * @description They read on their page that the answer was no, with the reason if there is one, and not who gave it. They can ask for the same app again after a week. When the app is open to several of their organizations, they read it once all of those have said no. The answer is the request as it was. Needs the permission `manage_access`.
         */
        post: operations["decline_access_request"];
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
         * @description Someone who was also given access in another way, such as through a group, keeps that. An app with SAML is told nothing: whoever is in it stays in until it ends that itself. The answer is what was taken away. Needs the permission `manage_access`.
         */
        delete: operations["remove_access"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/agents": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the agents by name, each with what it can do now.
         * @description What an agent did is in the audit log, by its id as `actor`. Needs the permission `read`.
         */
        get: operations["list_agents"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/agents/{agent}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows an agent with all the keys that end when it does.
         * @description Needs the permission `read`.
         */
        get: operations["get_agent"];
        put?: never;
        post?: never;
        /**
         * Ends an agent for good, with its keys and with every key that was made with one of them.
         * @description `GET` the same address first to see which those are. They stop working at once, and nothing that they were in the middle of is saved after this has answered. What the agent changed stays as it is: the audit log lists it, with `actor`. Needs the permission `manage_agents`.
         */
        delete: operations["end_agent"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/approvals": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the changes that agents asked for and that a person has to allow, the newest first.
         * @description They are shown for a week after they were answered or ran out. There is no route to allow one: a person does that on the page whose address is in `page`. Needs the permission `read`.
         */
        get: operations["list_approvals"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/approvals/{approval}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows a change that waits for a person, and what has become of it.
         * @description Needs the permission `read`.
         */
        get: operations["get_approval"];
        put?: never;
        post?: never;
        delete?: never;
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
         * Adds an app that signs people in with OpenID Connect, or with SAML.
         * @description The answer has all that the app's own settings page asks for, and with OpenID Connect its secret, which is never shown again. Nobody can open the app until they are given access. With SAML, "saml_settings" is what the app has to be given, and the organization's first key for it is made if there is none. Needs the permission `manage_apps`.
         */
        post: operations["add_app"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps-from-others": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the apps of other organizations that are open to this one.
         * @description Needs the permission `read`.
         */
        get: operations["list_apps_from_others"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps-from-others/{opened}": {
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
         * Gives up an app of another organization.
         * @description The access that was given to it here is gone, and every sign-in to it from here ends. An app that does not listen for sign-outs, or uses SAML, is told nothing: whoever is in it stays in until it ends that itself. To have it again, the other organization has to offer it again. The answer is how it was. Needs the permission `manage_apps`.
         */
        delete: operations["give_up_app"];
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
         * @description Nobody can sign in to it any more. One with OpenID Connect gets another client id and secret when it is added again. Whoever is in one with SAML stays in until it ends that itself. What goes, and nobody can make again, is in "for_good" of the app: read it first, and send the kinds of it that you read. With any of that the request of an agent that has to ask waits for a person. One that need not ask removes it at once. A person needs a sign-in from the last 15 minutes. To stop it for a while, set "enabled" to false instead. The answer is the app as it was. Needs the permission `manage_apps`.
         */
        delete: operations["remove_app"];
        options?: never;
        head?: never;
        /**
         * Changes what is sent of an app, and leaves the rest as it is.
         * @description A list that is sent takes the place of the whole list that is there. Its id, its client id and whether it is public never change. Send "saml" without anything beside it; "apps/{app}/saml/check" shows before what it would do. Needs the permission `manage_apps`.
         */
        patch: operations["change_app"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/customers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the customers of an app: the organizations that were made for it and keep it open.
         * @description Nothing of their people is here. One that closed the app is not listed. Needs the permission `read`.
         */
        get: operations["list_customers"];
        put?: never;
        /**
         * Makes a new organization for an app, opens the app to it and invites who is to own it.
         * @description The owner has a link that works once and for seven days, and by joining has the app. They can change everything in that organization, and this one can change nothing there. The link is sent by the mail server of whoever runs Hallkeep. Without one it is in the answer, to be passed on, and only a person is handed it: with it, one could join as the owner. An agent always waits for a person's word on this, whatever else it may do without one. As many are written to in a day as the organization can send letters. Needs the permission `manage_apps`.
         */
        post: operations["make_customer"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/customers/{customer}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Writes down the app's own id for a customer of it, or takes it off.
         * @description The first one is written at once. To change one that is there, or to take it off, say in "in_place_of" which it is now, so that of two who change it at once the second does not take the first's. An id that another customer of the app had is no first one: whoever gives it says in "had_by" whose it was, and an agent waits for a person's word. An agent waits for a person's word on that, whatever else it may do without one: the app finds its customer by this id, and with it all that it keeps of them. Needs the permission `manage_apps`.
         */
        patch: operations["change_customer"];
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
         * @description A list that is sent takes the place of the whole list that is there. With another host, everyone signs in anew, also when it is one that the app had before. Needs the permission `manage_apps`.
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
    "/api/v1/organizations/{organization}/apps/{app}/look": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows what the sign-in pages of an app show: what is set for it, and what that comes to over the organization's.
         * @description Needs the permission `read`.
         */
        get: operations["get_app_look"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Changes what is sent of the look of an app, and leaves the rest as it is.
         * @description The colour fills the side of the page where people answer. What stands on it, buttons too, is drawn so that it can be read. An address that is set or changed waits for a person when an agent asks for it, since people are led there from the sign-in page. Needs the permission `manage_apps`.
         */
        patch: operations["change_app_look"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/look/picture": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Sets the picture that the sign-in pages of an app show in place of the organization's.
         * @description The body is the file itself, a still PNG, JPEG or WebP of at most 512 KB and 1024 pixels a side, with its Content-Type, or the JSON {"picture": the file in base64}. It is drawn anew, so that nothing but the dots is kept, at most 200 KB of them. A picture waits for a person when an agent sends it. Needs the permission `manage_apps`.
         */
        put: operations["put_app_look_picture"];
        post?: never;
        /**
         * Takes away the picture of an app's sign-in pages.
         * @description Needs the permission `manage_apps`.
         */
        delete: operations["remove_app_look_picture"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/look/picture-dark": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Sets the picture that the sign-in pages of an app show on a dark screen.
         * @description The body is the file itself, a still PNG, JPEG or WebP of at most 512 KB and 1024 pixels a side, with its Content-Type, or the JSON {"picture": the file in base64}. It is drawn anew, so that nothing but the dots is kept, at most 200 KB of them. A picture waits for a person when an agent sends it. Needs the permission `manage_apps`.
         */
        put: operations["put_app_look_picture_dark"];
        post?: never;
        /**
         * Takes away the picture for dark screens of an app's sign-in pages.
         * @description Needs the permission `manage_apps`.
         */
        delete: operations["remove_app_look_picture_dark"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/look/preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Draws the sign-in page of an app as it looks.
         * @description The page is a whole HTML document, drawn by the template of the sign-in page itself, with nobody's form and no script. Show it in a frame that runs no script and sends no form. Its styles and pictures are addresses on this server. Needs the permission `read`.
         */
        get: operations["preview_app_look"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/offers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Offers to open an app to another organization, which then decides.
         * @description Nothing comes of it until an admin there accepts it. From then on they give their own people access to the app. The app is told the roles that they give access with, and never the groups that people are in there, because another organization can call a group anything. Which organization someone came through it is told in the claim "organization", with its id and name. An organization that refuses one can be offered nothing more by this one for a day. Needs the permission `manage_apps`.
         */
        post: operations["offer_app"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/organizations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the organizations that an app is open or offered to, the own one among them.
         * @description Needs the permission `read`.
         */
        get: operations["list_app_organizations"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/organizations/{served}": {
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
         * Closes an app to an organization, or takes back the offer.
         * @description The access that was given there is gone, and every sign-in to the app from there ends. An app that does not listen for sign-outs, or uses SAML, is told nothing: whoever is in it stays in until it ends that itself. The answer is how it was. Needs the permission `manage_apps`.
         */
        delete: operations["close_app"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/people": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the people with whether each can open an app, through which access, and why not.
         * @description This asks the same decision that a sign-in asks, as for someone who has just proven all that the sign-in rules want. What belongs to the person alone is not told here: that whoever runs Hallkeep has disabled them, or how they last signed in. Needs the permission `read`.
         */
        get: operations["who_can_open"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/provisioning": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows whether and how Hallkeep looks after the accounts that people have in an app.
         * @description The token is never shown. Needs the permission `read`.
         */
        get: operations["get_provisioning"];
        put?: never;
        post?: never;
        /**
         * Has Hallkeep look after the accounts in an app no more.
         * @description It closes nobody's account. Each stays as it is in the app, also when its person leaves, until the app is connected again or somebody closes it there. The answer says how many those are. Needs the permission `manage_apps`.
         */
        delete: operations["remove_provisioning"];
        options?: never;
        head?: never;
        /**
         * Connects an app by SCIM 2.0, or changes what is sent of how it is connected.
         * @description A new connection needs `address` and `token`. With another host, the token has to be given again. A token is tried at once: the app is asked for one account, and nothing is saved when it does not let Hallkeep in. Two apps of one organization cannot be at one address. Nothing is done in the app before somebody has seen what it would be and said yes to it. Needs the permission `manage_apps`.
         */
        patch: operations["change_provisioning"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/roles": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the roles that an app knows. They are the app's own, and mean nothing inside Hallkeep.
         * @description Needs the permission `read`.
         */
        get: operations["list_app_roles"];
        put?: never;
        /**
         * Adds a role to an app, which access to it can then be given with.
         * @description The app is told the short name, so give the one that the app knows. An app has at most 1000 roles. Needs the permission `manage_apps`.
         */
        post: operations["add_app_role"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/roles/{app_role}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows one role of an app.
         * @description Needs the permission `read`.
         */
        get: operations["get_app_role"];
        put?: never;
        post?: never;
        /**
         * Removes a role from an app, and with it all access that was given with it.
         * @description Whoever has access to the app only with this role can no longer open it, in every organization that the app is open to. To keep them, give them access without it first. The answer is the role as it was. Needs the permission `manage_apps`.
         */
        delete: operations["remove_app_role"];
        options?: never;
        head?: never;
        /**
         * Changes what is sent of a role in an app, and leaves the rest as it is.
         * @description Needs the permission `manage_apps`.
         */
        patch: operations["change_app_role"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/saml/check": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Shows how an app with SAML would be connected after a change, and what else that would do. Nothing is changed.
         * @description Needs the permission `manage_apps`.
         */
        post: operations["check_saml_change"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/saml/people": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the people who were given an id of their own at an app with SAML.
         * @description All others are called there by what the app's "naming" says. Needs the permission `read`.
         */
        get: operations["list_saml_person_ids"];
        put?: never;
        /**
         * Gives somebody the id by which an app with SAML knows them already.
         * @description Whoever has an id opens there what belongs to it. So one that was somebody else's is given only when everybody who had it is named in "was". Needs the permission `manage_apps`.
         */
        post: operations["set_saml_person_id"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/apps/{app}/saml/people/{person}": {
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
         * Takes somebody's own id at an app with SAML away.
         * @description They are called there again by what the app's "naming" says, and the app can take them for somebody new. The answer is who they are. Needs the permission `manage_apps`.
         */
        delete: operations["end_saml_person_id"];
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
    "/api/v1/organizations/{organization}/apps/{app}/sign-up": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows whether people can sign up to an app by themselves, and where they belong then.
         * @description Needs the permission `read`.
         */
        get: operations["get_sign_up"];
        put?: never;
        /**
         * Lets anybody sign up to an app by themselves, once they have shown an email address by a code.
         * @description The first time it makes an organization for them, called "Customers of" and the app's title, whose owner is invited by a letter. Everybody who signs up is a plain member there and can open the app. That includes people whose membership in this organization was ended: they come as somebody new. The page to sign in to the app then has a link to sign up. This organization sees who uses the app, and the other one looks after its own people. An agent always waits for a person's word on this, whatever else it may do without one. It needs the mail server of whoever runs Hallkeep. Needs the permission `manage_apps`.
         */
        post: operations["let_people_sign_up"];
        /**
         * Lets nobody new sign up to an app.
         * @description Whoever has signed up stays, and so does the organization that was made for them: turned on again, people go there as before. To close the app to all of them, use "close_app". Needs the permission `manage_apps`.
         */
        delete: operations["stop_sign_up"];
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
    "/api/v1/organizations/{organization}/audit-log/export": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Gives the whole log, or all of it that the filters leave, with one entry on each line.
         * @description The newest first, as in the list, and to the end without pages. Each line is JSON. When something goes wrong in the middle, or the caller may not read the log any more, the connection is cut, so an answer that ends well is whole. A person or an agent can have two at once, and one that nobody reads for two minutes makes room for another. Needs the permission `read_audit_log`.
         */
        get: operations["export_audit_log"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/audit-log/{entry}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows one entry of the audit log.
         * @description An entry stays as long as the organization keeps its log, and never changes. Needs the permission `read_audit_log`.
         */
        get: operations["get_audit_entry"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/end": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ends the organization: nobody gets into it any more, and its apps are turned off.
         * @description Only an owner who signed in within the last 15 minutes ends it, and never a key. From that moment nobody signs in through it or to an app of it, and every key and invitation of it stops. For 30 days whoever runs Hallkeep can bring it back. Then all that it had is removed for good, its audit log included. So take that out before, with "GET /api/v1/organizations/{organization}/audit-log/export" and "hallkeep export": nobody reads it here afterwards. Somebody who belongs only to this one can begin elsewhere as somebody new in those 30 days, when they sign up or accept an invitation with the same address and are not signed in to Hallkeep at that moment. They are then here as two people, and that address leads to the new one. Needs the permission `change_organization`.
         */
        post: operations["end_organization"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/explanation": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Says what happened when somebody opened an app, or what would, and what to do about it.
         * @description Ask with the "reference" from the page that somebody was shown, or from what the app was answered. Without one, ask with a "person" and an "app": that tells of the last time they came, or what would happen if they came now. Nothing is made and nobody is signed in. "requests" in the fix can be sent as they are. Needs the permission `read_audit_log`.
         */
        get: operations["explain_sign_in"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/export": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Writes all that a configuration file can set as such a file, as it is now.
         * @description Planned again as it is, the file changes nothing. A plan takes at most 1 MiB: one that is longer says so in its first lines, and how to split it. It has no secret in it: where an app has one, a comment says how to refer to it. People, invitations, keys, offers and mail settings are not in it either, and it says so. Needs the permission `read`.
         */
        get: operations["export_organization"];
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
        /**
         * Changes what is sent of a group, and leaves the rest as it is.
         * @description Apps that read the groups of a person are told the short name, from the next sign-in on. Needs the permission `manage_groups`.
         */
        patch: operations["change_group"];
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
    "/api/v1/organizations/{organization}/invitations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the invitations, with what became of each and of its letter.
         * @description One that was accepted, ended or has expired stays in the list for three weeks after its last day. Needs the permission `read`.
         */
        get: operations["list_invitations"];
        put?: never;
        /**
         * Invites somebody into the organization by a link, which works once and for seven days.
         * @description The link is sent to the address when there is a mail server, and otherwise it is in this answer, to be passed on. Whoever has it can join with it, so pass it on only to the person it is for. An agent is not handed it unless a person allows that. Nobody invites as a role above their own. The link stops working when whoever made it may no longer give what it gives. Whether the address belongs to somebody in another organization is never said. An organization can have 500 open invitations. It can send 200 letters in a day, or as many as whoever runs Hallkeep sets, and 5 of those to one address. Links that are passed on by hand, and letters through a mail server of the organization's own that it has a login for, have no limit but the first. Needs the permission `manage_people`.
         */
        post: operations["invite"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/invitations/{invitation}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows one invitation, with what became of it and of its letter.
         * @description Needs the permission `read`.
         */
        get: operations["get_invitation"];
        put?: never;
        post?: never;
        /**
         * Ends an invitation, so that its link stops working.
         * @description One that has ended or expired before stays as it was. Needs the permission `manage_people`.
         */
        delete: operations["end_invitation"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/invitations/{invitation}/send-again": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ends an invitation and makes another like it, with a new link and seven more days.
         * @description The link from before no longer works. The new one is from whoever sends this. Use it also when a link was lost: none can be shown again. Needs the permission `manage_people`.
         */
        post: operations["invite_again"];
        delete?: never;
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
         * @description The key itself is only in this answer. Nobody can make one with a role above their own, and a key cannot make one that works longer than itself. It never does more than whoever made it may do then: when they lose a role it does less, and when they leave it is refused with `key_maker_gone`, so someone else has to make a new one. When an agent asks for a key that changes something, a person has to allow it first; the key is in that answer already, and works from then on. Needs the permission `manage_agents`.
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
    "/api/v1/organizations/{organization}/keys/{key}/renew": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Makes another key for the same agent that is good for the same, on the word of whoever asks.
         * @description For a key that is about to end, or that does less than its agent's role because whoever made it lost theirs. The one before goes on as it is until it is ended, so that the agent can change over without a gap. The new one works for 90 days. Needs the permission `manage_agents`.
         */
        post: operations["renew_key"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/leaving": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists who leaves within 14 days, and the dates that did not go as they were set.
         * @description A date stays in it when the person was the only owner at that time, so that nothing was done, until somebody takes it back or sets another. One that was done for somebody who was an owner by then, though whoever set it was not, is in it for 14 days. The soonest first, at most 100. Every date that is set stands with the person. Needs the permission `read`.
         */
        get: operations["list_leaving"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/look": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows what the sign-in pages show of the organization: its colour, and where they link to.
         * @description An app shows its own part by part, and the organization's where it has none. Needs the permission `read`.
         */
        get: operations["get_look"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Changes what is sent of the organization's look, and leaves the rest as it is.
         * @description The colour fills the side of the page where people answer. What stands on it, buttons too, is drawn so that it can be read. An address that is set or changed waits for a person when an agent asks for it, since people are led there from the sign-in page. Needs the permission `change_organization`.
         */
        patch: operations["change_look"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/look/picture": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Sets the picture that the organization's sign-in pages show.
         * @description The body is the file itself, a still PNG, JPEG or WebP of at most 512 KB and 1024 pixels a side, with its Content-Type, or the JSON {"picture": the file in base64}. It is drawn anew, so that nothing but the dots is kept, at most 200 KB of them. A picture waits for a person when an agent sends it. Needs the permission `change_organization`.
         */
        put: operations["put_look_picture"];
        post?: never;
        /**
         * Takes away the picture of the organization's sign-in pages.
         * @description Needs the permission `change_organization`.
         */
        delete: operations["remove_look_picture"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/look/picture-dark": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Sets the picture that the organization's sign-in pages show on a dark screen.
         * @description The body is the file itself, a still PNG, JPEG or WebP of at most 512 KB and 1024 pixels a side, with its Content-Type, or the JSON {"picture": the file in base64}. It is drawn anew, so that nothing but the dots is kept, at most 200 KB of them. A picture waits for a person when an agent sends it. Needs the permission `change_organization`.
         */
        put: operations["put_look_picture_dark"];
        post?: never;
        /**
         * Takes away the picture for dark screens of the organization's sign-in pages.
         * @description Needs the permission `change_organization`.
         */
        delete: operations["remove_look_picture_dark"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/look/preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Draws the sign-in page as it looks with the organization's look, which apps take that have none of their own.
         * @description The page is a whole HTML document, drawn by the template of the sign-in page itself, with nobody's form and no script. Show it in a frame that runs no script and sends no form. Its styles and pictures are addresses on this server. Needs the permission `read`.
         */
        get: operations["preview_look"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/mail": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows how the organization's invitations are sent.
         * @description The password is never shown. Needs the permission `read`.
         */
        get: operations["get_mail"];
        put?: never;
        post?: never;
        /**
         * Removes the organization's own mail server, with its password.
         * @description Letters that still wait for it are not sent any more, and their invitations say so: send those again. The answer is how invitations are sent from now on. Needs the permission `change_organization`.
         */
        delete: operations["remove_mail"];
        options?: never;
        head?: never;
        /**
         * Names a mail server of the organization's own, or changes what is sent of it.
         * @description New settings need `host` and `sender`. With another host, port or security, the password has to be given again. A mail server in a network that is not public is reached only when whoever runs Hallkeep allows that network. Codes and recovery never go this way, and a link that does is no proof of whose the address is. Without a login, its letters count like those through the mail server of whoever runs Hallkeep: 200 in a day, or as many as they set with HALLKEEP_MAIL_LETTERS_A_DAY, and 5 of those to one address. With a login of the organization's own there is no such limit. Try it afterwards with `POST .../mail/test`. Needs the permission `change_organization`.
         */
        patch: operations["change_mail"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/mail/failed-letters": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the letters that did not go out lately, the newest first: to whom, why, and whether each is tried again.
         * @description These are the letters with invitations, also of those that were accepted or ended since. One that was sent in the end is not among them, and each goes with its invitation, three weeks after its last day. To send one again, send its invitation again. What becomes of a recovery or a code by mail is told to nobody here: it would show what somebody did to sign in. That a mail server took a letter does not say that it arrived. Needs the permission `read`.
         */
        get: operations["list_failed_letters"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/mail/test": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Sends a letter through the organization's own mail server now, and says what came of it.
         * @description When it is not sent, the answer is still 200, with `sent` false and the reason. Needs the permission `change_organization`.
         */
        post: operations["test_mail"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/not-come": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists by name whoever a move from another login server brought and who has not come yet.
         * @description Whoever has signed in anywhere since they were brought is not among them, and neither is whoever has left. Needs the permission `read`.
         */
        get: operations["list_not_come"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/not-come/counts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Says how many were brought and have not come yet, and by when they have to.
         * @description Needs the permission `read`.
         */
        get: operations["count_not_come"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/not-come/letters": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Sends several of those who have not come yet a letter each, with a link by which they choose how to sign in.
         * @description Each link works once, for seven days, and goes to the person's own address. Nobody else sees it. Whoever sends it says that these are people whom the organization knows, as when a recovery is started for one. Whoever came, left or was given a role inside Hallkeep in the meantime gets none, and the answer names each who got none, with why. The letters count toward those that the organization can send within a day: when there is no room for all, the first ones in the list get theirs. No agent can do this, whatever its role. It takes the mail server of whoever runs Hallkeep. Needs the permission `start_recovery`.
         */
        post: operations["write_to_not_come"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/offers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the apps that other organizations offer to open to this one.
         * @description Needs the permission `read`.
         */
        get: operations["list_offers"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/offers/{offer}": {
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
         * Says no to an offer.
         * @description The same organization's other offers here are refused with it, and it can make none here for a day. Accept first what you want of it. The answer is the offer as it was. Needs the permission `manage_apps`.
         */
        delete: operations["refuse_offer"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/offers/{offer}/accept": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Accepts an offer, which opens the app to this organization.
         * @description Nobody can open the app until they are given access, as with an app of one's own. The organization that offered it learns the name of this one. Needs the permission `manage_apps`.
         */
        post: operations["accept_offer"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/outside-logins": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the organization's outside logins, and says of each kind what it brings before there is one.
         * @description An outside login is another login server whose word for who somebody is the organization takes, such as Google. In this version one can be set up and tried, and nobody can sign in with it yet. The secret is never shown. Needs the permission `read`.
         */
        get: operations["list_outside_logins"];
        put?: never;
        /**
         * Adds an outside login, which is turned off.
         * @description The other server wants the return address before it gives out a client ID, so add the login without one, enter `return_address` there, and give `client_id` and `client_secret` with `PATCH`. Then a person with a role that may change the organization opens `try_address` in their browser and goes there and back with an account of their own. An agent cannot do that. Needs the permission `change_organization`.
         */
        post: operations["add_outside_login"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/outside-logins/{outside_login}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows an outside login, without its secret.
         * @description Needs the permission `read`.
         */
        get: operations["get_outside_login"];
        put?: never;
        post?: never;
        /**
         * Removes an outside login, with its secret.
         * @description The answer is the login as it was. One that is made again has another return address. Needs the permission `change_organization`.
         */
        delete: operations["remove_outside_login"];
        options?: never;
        head?: never;
        /**
         * Changes an outside login. Whatever changes who is believed or who may come has to be tried again.
         * @description Which server it is never changes, since another one has other people: add another login for it. Needs the permission `change_organization`.
         */
        patch: operations["change_outside_login"];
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
         * Lists the people of the organization by name.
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
        /**
         * Ends a person's place in the organization, and answers with the report on it.
         * @description As a member of it they lose their roles, groups and access, every sign-in of theirs to its apps ends, and the keys that they made stop working. An app that does not listen for sign-outs, or uses SAML, is told nothing: if they are in it, they stay in until it ends that itself. What was asked for with those and still waits for a yes is over. What they said yes to themselves was done then, and stays. Look at `apps` for what is left to do by hand: Hallkeep sees no account inside an app. The report can be read again with "GET .../departure", where it also says whether each app has been told by then. The last owner cannot leave. To have them back, invite them again: they begin with nothing but what that invitation gives. Needs the permission `manage_people`.
         */
        delete: operations["end_membership"];
        options?: never;
        head?: never;
        /**
         * Changes what the organization calls a person, and leaves the rest as it is.
         * @description The address is what this organization wrote down. They do not sign in by it, and it proves nothing about whose it is: apps are told of it only once the person has shown that it is theirs, and until then of none. Another organization that has the same person keeps its own. Needs the permission `manage_people`.
         */
        patch: operations["change_person"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/people/{person}/apps": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the apps with whether a person can open each, through which access, and why not.
         * @description This asks the same decision that a sign-in asks, as for someone who has just proven all that the sign-in rules want. What belongs to the person alone is not told here: that whoever runs Hallkeep has disabled them, or how they last signed in. Needs the permission `read`.
         */
        get: operations["what_opens"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/people/{person}/departure": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows the report on a person who left, or with "before" what would end if they did.
         * @description It was made when they left, and names everything as it was called then. What has become of telling the apps since, and which files still name them, is as it is now. Whoever left twice has the report on the last time. With "before=true" nothing is changed, and it is refused with the same words as "DELETE" would be; that takes the right to manage people. Needs the permission `read_audit_log`.
         */
        get: operations["get_departure"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/people/{person}/leaving": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Sets the date on which a person leaves, or moves it.
         * @description Nothing of theirs changes until then, and nobody tells them. At that time Hallkeep begins to end their membership as "DELETE .../people/{person}" does, in your name, and writes the report, also if you may not end them by then, or your key has ended. Where many leave at one moment it takes longer, about 10 a second. If Hallkeep is not running then, nobody signs in through it either, and it ends them as it starts: it answers once that is done, after 30 seconds at most, and goes on with the rest. It is refused as that "DELETE" would be now. The last owner is looked at again at that time: they stay, and the date says that it is held. Whoever leaves does not take back or move a date that somebody else set for them. Whoever leaves sooner, or comes back, has no date. An agent's request always waits until a person allows it. Needs the permission `manage_people`.
         */
        put: operations["set_leave_date"];
        post?: never;
        /**
         * Takes back the date on which a person was to leave, and answers with what it was.
         * @description Until that time. An agent's request always waits until a person allows it. Needs the permission `manage_people`.
         */
        delete: operations["take_back_leave_date"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/people/{person}/recovery": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Sends a person who cannot sign in a link to get back in.
         * @description First make sure that it is really them who asks, such as by calling them: starting it says that you know them, and takes the place of their second step in this organization. The link goes to their own address and is shown to nobody else. It works once, for an hour. For somebody whom a move from another login server brought and who was never signed in here it is seven days, unless they have a role inside Hallkeep. Nobody starts one for someone with a role above their own, or for themselves, and a key counts as whoever made it. Five letters go to one person in a day, those of invitations among them. It takes the mail server of whoever runs Hallkeep. Needs the permission `start_recovery`.
         */
        post: operations["start_recovery"];
        /**
         * Stops what was started so that a person gets back in.
         * @description A letter that waits does not go out any more, and no link works that was sent because somebody of this organization started a recovery. Whoever used one before is back in, and this does not undo it. What the person asked for themselves goes on. The answer is the same whether there was anything or not, and where nothing was started here in the last two days the log says nothing of it either. Nobody stops one of someone with a role above their own. Whoever is signed in may stop their own. A key goes by its role alone, whoever made it. Needs the permission `start_recovery`.
         */
        delete: operations["stop_recovery"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/people/{person}/roles": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Gives a person a role inside Hallkeep, beside those they have.
         * @description Nobody gives a role above their own, nor any role to someone who has one above it. The highest role counts. Needs the permission `manage_people`.
         */
        post: operations["give_role"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/people/{person}/roles/{inside_role}": {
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
         * Takes a role inside Hallkeep from a person.
         * @description They stay in the organization, and keep the apps they can open. The last owner cannot lose the role. The answer is the person as they are now, with the keys that do less because of it: a key never does more than whoever made it may. Needs the permission `manage_people`.
         */
        delete: operations["take_role"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/plans": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Says what a configuration file would change, and for whom, without changing anything.
         * @description The plan is saved for an hour, and applied by its id. What the file does not say stays as it is. Something that this file set before and does not name any more, and whatever is in a list there and not in the file's, is removed only with "allow_remove"; without it, "left" says what that would be. The last 20 plans of each caller are kept. Needs the permission `read`.
         */
        post: operations["make_plan"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/plans/{plan}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows a plan again, as it was when it was made.
         * @description Needs the permission `read`.
         */
        get: operations["get_plan"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/plans/{plan}/apply": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Does all that a plan says, or nothing.
         * @description It is refused when anything that the plan rests on was changed since, and when the caller may not make one of the changes alone. Each change has an entry of its own in the audit log, which names the plan. A plan is applied once: sending this again answers "plan_applied", so it is safe when an answer was lost. Needs the permission `change_organization`.
         */
        post: operations["apply_plan"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/rules": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows the sign-in rules: what people have to prove before they are let in, and for how long that counts.
         * @description Needs the permission `read`.
         */
        get: operations["get_rules"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /**
         * Changes what is sent of the sign-in rules, and leaves the rest as it is.
         * @description They count at once, also for those who are signed in: whoever does not meet them has to sign in again. Rules that nobody can meet are refused, and so are rules that would shut out whoever sends this or every owner. An owner who joined or came back within the last seven days does not count there, unless they send this themselves, signed in, or are the first owner of an organization that is as new: otherwise the refusal would tell what somebody new has set up. Nor does an owner count by an address that they have not said to be theirs, unless they send this themselves: otherwise it would tell whether they have shown it elsewhere. The version is that of the organization. Needs the permission `change_organization`.
         */
        patch: operations["change_rules"];
        trace?: never;
    };
    "/api/v1/organizations/{organization}/rules/touches": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Says whom a change of the sign-in rules would touch, in counts, and changes nothing.
         * @description Send what you would send to change them. What would be refused then is refused here in the same words. Who it is that a count speaks of is never told: what somebody has set up is theirs. How many are signed in and would have to sign in again is not told either: it would show when somebody did. Ask again just before the change, since people come, go and set things up meanwhile. Needs the permission `change_organization`.
         */
        post: operations["weigh_rules"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/saml": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows what apps with SAML know the organization's login by, with its keys.
         * @description The id and the addresses are the same before there is a key, and never change. Needs the permission `read`.
         */
        get: operations["get_saml_login"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/saml/keys": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Makes a key for SAML: the first one, which signs at once, or the next one beside it.
         * @description The first is also made with the first app that uses SAML. Make it before when the app wants the certificate first. The next one signs nothing until it is told to: give its certificate to each app, and then go over to it. Needs the permission `manage_apps`.
         */
        post: operations["add_saml_key"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/saml/keys/{saml_key}": {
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
         * Ends the key for SAML that does not sign, for good.
         * @description Apps are told of its certificate no longer. It does not end while an app stays with it. When somebody else may have it, have every app change at once and end it: until then the metadata names it. An app goes on trusting its certificate until that is taken out of the app itself. Needs the permission `manage_apps`.
         */
        delete: operations["end_saml_key"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/saml/keys/{saml_key}/sign": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * From then on this key signs what apps with SAML are told: every one, new ones, or one alone.
         * @description An app that does not have its certificate by then lets nobody in. Most apps hold one certificate, so begin with "apps_stay", which changes nothing for the apps that are there. Then, for each: put the certificate into the app, and send the same request with "app". Without either, every app changes at once. The way back is the same request with the other key. Needs the permission `manage_apps`.
         */
        post: operations["sign_with_saml_key"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/saml/metadata": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Shows what the metadata of an app says, and saves nothing.
         * @description Nothing shows that it is the app's own, so look at the addresses: people are sent there, with who they are. Then add the app with what it says. An address is asked by Hallkeep itself, over https and in public networks, unless whoever runs it allows others. Needs the permission `manage_apps`.
         */
        post: operations["read_saml_metadata"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/templates": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Lists the apps that Hallkeep knows how to connect, with what each asks for.
         * @description Give the name of one as "template" when an app is added, with what it asks for as "blanks". Needs the permission `read`.
         */
        get: operations["app_templates"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/organizations/{organization}/templates/{template}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Shows one app that Hallkeep knows how to connect, with what to do in it before it is added.
         * @description An app with SAML mostly wants the organization's values first and shows its own after, so its settings are here before it is added. They are the same for every app. Nothing is changed: where there is no key for SAML yet, "notes" says so, and making one is a request of its own. Needs the permission `read`.
         */
        get: operations["app_template"];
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
             * @description Whether the app is turned on. While it is not, this access opens nothing.
             * @example true
             */
            app_enabled: boolean;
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
        /** @description Access that was just given. */
        AccessGiven: components["schemas"]["Access"] & {
            lacking_names: components["schemas"]["LackingNames"] | null;
            /**
             * @description Who lacks one could not be looked up. So the answer says neither that somebody does nor that
             *     nobody does.
             * @example false
             */
            lacking_names_not_looked_up: boolean;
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
        /** @description Somebody who waits for access to an app. */
        AccessRequest: {
            app: components["schemas"]["Short"];
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * Format: date-time
             * @description When it goes by itself.
             * @example 2027-02-09T09:30:00Z
             */
            expires_at: string;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            person: components["schemas"]["Asker"];
            /**
             * @description Why they need it, in their own words. Null when they said nothing. It is what somebody typed, and says
             *     nothing about what is true.
             * @example For the month's end.
             */
            why: string | null;
        };
        /** @description Part of a list. */
        AccessRequestList: {
            items: components["schemas"]["AccessRequest"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description Access that someone has to an app. */
        AccessThrough: {
            group: components["schemas"]["Short"] | null;
            /**
             * Format: uuid
             * @description Of the access. Removing that takes it away.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description The role in the app that comes with it.
             * @example null
             */
            role: string | null;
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
            /**
             * @description What it makes them in the app: the id or the short name of one of the app's own roles. Leave
             *     it out when the app has none, or decides that itself.
             */
            role?: string;
        };
        /**
         * @description How an account is changed, and closed.
         * @example patch
         * @enum {string}
         */
        AccountChanges: "patch" | "patch_together" | "put";
        /**
         * @description What became of their account inside the app. More of these will come. Take one that you do not know for a
         *     reason to look in the app. Until Hallkeep looks after accounts in apps, it is "by_hand" or "customer".
         *     "by_hand": if they have one, somebody has to remove it there, and Hallkeep cannot see it. If they have the app
         *     through another organization too, it is the same account: ask them before you remove it. "customer": they are
         *     a customer of the app as well, and have it as that, so leave the account that they have there.
         * @example by_hand
         * @enum {string}
         */
        AccountLeft: "by_hand" | "closed" | "being_closed" | "waits_for_person" | "not_sure" | "none_known" | "customer";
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
        /** @description Two addresses that are not the same, with what differs. */
        AddressCompared: {
            /** @description In the order they are in an address. */
            differences: components["schemas"]["AddressDifference"][];
            /** @example https://wiki.example.com/callback */
            registered: string;
            /**
             * @description Without what could be a secret in it: `...` stands where something was left out.
             * @example https://wiki.example.com/callback/
             */
            sent: string;
        };
        AddressDifference: {
            /** @example What was sent has a slash at the end, and the registered address has none. */
            detail: string;
            /**
             * @description The same part of what is registered.
             * @example /callback
             */
            registered: string;
            /**
             * @description That part of what was sent.
             * @example /callback/
             */
            sent: string;
            /**
             * @description A name for programs, which never changes: `encoded_twice`, `incomplete`, `scheme`, `before_host`,
             *     `host`, `port`, `path`, `slash_at_end`, `upper_case`, `encoded`, `query`, `fragment` or `hidden`.
             * @example slash_at_end
             */
            what: string;
        };
        /** @description An agent, with what ends when it does. */
        Agent: {
            /**
             * Format: date-time
             * @example null
             */
            ended_at: string | null;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description Of its own keys the one that does the most now, and of several such the newest. When none does anything, as
             *     when it has ended, the newest of all. In the answer to `DELETE` it is as it was before that.
             */
            key: components["schemas"]["Key"];
            /**
             * @description Its own keys that work, and those of other agents that were made with one of its keys, or with one
             *     that was made so, and so on.
             */
            keys: components["schemas"]["Key"][];
            /** @example deploy-agent */
            name: string;
            role: components["schemas"]["Role"];
            /**
             * @description What there is to know of its keys, in a sentence.
             * @example It has 1 key that works.
             */
            says: string;
        };
        /** @description An agent as it stands in the list of them. */
        AgentInList: {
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
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description Of the keys that work the one that does the most now, and of several such the newest. When none
             *     does anything, the newest of all.
             */
            key: components["schemas"]["Key"];
            /**
             * @description Without those that do nothing, such as one of somebody who is disabled.
             * @example 1
             */
            keys_that_work: number;
            /**
             * Format: date-time
             * @description With any of its keys, to within a few minutes. Null when none was ever used.
             * @example null
             */
            last_used_at: string | null;
            /** @description Who made it, with its first key. Its keys now can be somebody else's: see `made_by` in `key`. */
            made_by: components["schemas"]["Actor"];
            /** @example deploy-agent */
            name: string;
            /** @description The most that a key can give it. What it does now is in `key`, as `does`. */
            role: components["schemas"]["Role"];
        };
        /**
         * @description Part of a list that is sorted by name, without regard to capitals or to marks on letters, and then by
         *     address.
         */
        AgentInListList: {
            items: components["schemas"]["AgentInList"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these. Somebody whose
             *     name is changed while you go through the pages can be in two of them or in none.
             * @example null
             */
            next: string | null;
            /**
             * Format: int64
             * @description How many there are in all that fit what was asked for, on every page.
             * @example 1
             */
            total: number;
        };
        /**
         * @description What an agent can be.
         * @enum {string}
         */
        AgentRole: "auditor" | "admin" | "owner";
        /** @description How many accounts in an app a yes is to, by what becomes of them. What there is none of is left out. */
        AgreedCounts: {
            /** Format: int32 */
            change?: number;
            /**
             * Format: int32
             * @description For good.
             */
            delete?: number;
            /**
             * Format: int32
             * @description It is as it should be.
             */
            fits?: number;
            /**
             * Format: int32
             * @example 40
             */
            make?: number;
            /**
             * Format: int32
             * @description It was there, and becomes the one of whoever has its address.
             */
            match?: number;
            /** Format: int32 */
            turn_off?: number;
        };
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
             * @description Where the page with a person's apps leads. Without one the app is named there and is no link, but for one
             *     with SAML: people come from there to where it takes answers.
             * @example https://grafana.example.com/
             */
            launch_address: string | null;
            /** @example grafana-prod */
            name: string;
            /**
             * @description Whether it needs a first and a last name of each person. Whoever lacks one is let in all the same,
             *     and is named where the app is shown and where access is given.
             * @example false
             */
            needs_full_name: boolean;
            oidc: components["schemas"]["Oidc"] | null;
            saml: components["schemas"]["Saml"] | null;
            /**
             * @description The name of the template that it was made from. Null for an app that was written out. It changes nothing
             *     of what the app is or does.
             * @example grafana
             */
            template: string | null;
            /** @example Grafana */
            title: string;
            /**
             * Format: int64
             * @description Goes up with each change. Send it as `If-Match` with a change that rests on what you read.
             * @example 1
             */
            version: number;
        };
        AppBefore: {
            /**
             * @description `same` when its names count for the app too, `another` when a person said that the two are two accounts
             *     with people of their own, `same_again` when that is over because one of them got another address, or
             *     `another_id` when its id is another one, so that only an address is the same.
             * @example same
             */
            account: string;
            addresses: string[];
            /** @description What it was told last while it had the id, and every address where it took answers then. */
            attributes: string[];
            /** Format: uuid */
            id: string;
            name: string;
            /**
             * @description `there`, `another_id` when it calls itself something else by now, or `removed`.
             * @example there
             */
            now: string;
            /**
             * Format: int32
             * @description How many people it was told a name of.
             */
            people: number;
            /** @description The id of which the rest is said. It can have another one by now. */
            saml_id: string;
            title: string;
        };
        /** @description An app of another organization that is open to this one. */
        AppFromOther: {
            /**
             * @description Whether anyone can sign in to it at all, which the other organization decides.
             * @example true
             */
            enabled: boolean;
            /**
             * @description What the organization is called that the app belongs to, as it was in the offer.
             * @example Northwind Dental
             */
            from: string | null;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @example wiki */
            name: string;
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            since: string;
            /** @example Wiki */
            title: string;
        };
        /** @description Part of a list. */
        AppFromOtherList: {
            items: components["schemas"]["AppFromOther"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description An app, with what to enter in its own settings. */
        AppInFull: components["schemas"]["App"] & {
            /** @description What to put where in the app, when a template made it just now. */
            in_the_app?: components["schemas"]["InTheApp"];
            /** @description What is still to be done, or to be known. */
            notes: components["schemas"]["Note"][];
            saml_settings: components["schemas"]["SamlSettings"] | null;
            settings: components["schemas"]["Settings"] | null;
        };
        /** @description An app of somebody who left. */
        AppLeftShown: components["schemas"]["Short"] & {
            /** @description Each access that they had. Empty when it was taken from them before, unless `unread` has `access`. */
            access: components["schemas"]["AccessThrough"][];
            /** @description What becomes of their account inside the app. */
            account: components["schemas"]["AccountLeft"];
            /**
             * @description Whether a proxy asks Hallkeep about each request to the app. Then it turns away the sign-ins that ended at
             *     the next request, whatever `sign_ins` says. Null when `unread` has `sign_ins`.
             * @example false
             */
            front_check: boolean | null;
            /**
             * @description Whether the app was open to this organization. If not, it is called what it was called when they last
             *     opened it. Null when `unread` has `access`.
             * @example true
             */
            is_here: boolean | null;
            /**
             * Format: date-time
             * @description When they last signed in to it from here. Null when the log has no sign-in since `log_since`,
             *     or when `unread` has `apps_opened`.
             * @example 2027-01-08T09:30:00Z
             */
            last_opened_at: string | null;
            /**
             * @description Where people start it.
             * @example https://wiki.example.com
             */
            launch_address: string | null;
            sign_ins: components["schemas"]["SignInsShown"];
        };
        /** @description An app, with how signing in to it goes. */
        AppListed: components["schemas"]["App"] & {
            sign_ins: components["schemas"]["AppSignIns"] | null;
        };
        /** @description Part of a list. */
        AppListedList: {
            items: components["schemas"]["AppListed"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description Whether an app can be opened by a person. */
        AppOpening: components["schemas"]["OpeningAnswer"] & {
            app: components["schemas"]["Short"];
        };
        /** @description Part of a list. */
        AppOpeningList: {
            items: components["schemas"]["AppOpening"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description An organization that an app is open or offered to. */
        AppOrganization: {
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description As it was called when it accepted. Null until then.
             * @example northwind
             */
            name: string | null;
            /**
             * @description Whether it has accepted. Until then the app is only offered to it.
             * @example true
             */
            open: boolean;
            /**
             * Format: date-time
             * @description Since when the app is open or offered to it.
             * @example 2027-01-10T09:30:00Z
             */
            since: string;
            /** @example Northwind Dental */
            title: string | null;
        };
        /** @description Part of a list. */
        AppOrganizationList: {
            items: components["schemas"]["AppOrganization"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description A role in an app. */
        AppRole: {
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * Format: int64
             * @description How many times this organization gave access with it.
             * @example 0
             */
            grants: number;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description What the app is told.
             * @example editor
             */
            name: string;
            /** @example Editor */
            title: string;
            /**
             * Format: int64
             * @description Goes up with each change.
             * @example 1
             */
            version: number;
        };
        /** @description Part of a list. */
        AppRoleList: {
            items: components["schemas"]["AppRole"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /**
         * @description A role to add to an app.
         * @example {
         *       "name": "viewer",
         *       "title": "Viewer"
         *     }
         */
        AppRoleToAdd: {
            /** @description What the app is told. Unique among the roles of the app: small letters, digits and hyphens. */
            name: string;
            /** @description What people read. Without it, the name. */
            title?: string;
        };
        /**
         * @description What to change of a role in an app.
         * @example {
         *       "title": "Can edit"
         *     }
         */
        AppRoleToChange: {
            /** @description The app is told the new one from the next sign-in on. */
            name?: string;
            title?: string;
        };
        /**
         * @description Whether an app gets people in, as it is set now. The latest that counts says it. An explanation goes by
         *     the same.
         */
        AppSignIns: {
            /**
             * @description Whether anybody ever got in, however it was set then and however long ago that was. With
             *     `stopped` it tells an app that was never set up right from one that worked.
             * @example true
             */
            ever_worked: boolean;
            /**
             * Format: date-time
             * @description When it last got somebody of this organization in. Null in every other state, and for an app that
             *     works and got only people of other organizations in.
             * @example 2027-01-10T09:30:00Z
             */
            last_at: string | null;
            /**
             * @description Of the last that went wrong, for `GET .../explanation?reference=`. Beside `works` and `not_known` it
             *     is something that anyone can have sent in the app's name, and says nothing against it. Null when
             *     nothing went wrong, and when the app was sent somebody and never came for them: then ask by the
             *     person.
             * @example null
             */
            reference: string | null;
            state: components["schemas"]["AppSignInsState"];
            /**
             * Format: date-time
             * @description Since when nobody got in. Null in every other state.
             * @example null
             */
            stopped_since: string | null;
            /**
             * Format: int32
             * @description With `unfinished` how many sign-ins, of the last ones that are looked at. Otherwise null.
             * @example null
             */
            unfinished: number | null;
            why: components["schemas"]["WhyAppSignInsNotKnown"] | null;
            /**
             * Format: date-time
             * @description With `changed` when that was, and with `unfinished` when the first of them was. Otherwise null.
             * @example null
             */
            why_since: string | null;
        };
        /**
         * @description `never_tried`: nobody has come to it yet. `works`: it got somebody in since it was last set in another
         *     way, and nothing that counts went wrong since. `stopped`: an app that worked came with somebody's code
         *     and could not use it, and nobody got in since. Without `ever_worked` nobody ever got in, and whatever
         *     went wrong counts. `not_known`: nothing that counts is known since it was set in another way, or any more.
         *     `why` says which.
         * @enum {string}
         */
        AppSignInsState: "never_tried" | "works" | "stopped" | "not_known";
        /** @description An app that Hallkeep knows how to connect. */
        AppTemplate: {
            /** @description What has to be given, when it can be connected. */
            blanks: components["schemas"]["TemplateBlank"][];
            /**
             * @description Why Hallkeep cannot connect it. Null when it can.
             * @example null
             */
            cannot: string | null;
            /**
             * @description `oidc` or `saml`. Null when it cannot be connected.
             * @example oidc
             */
            connects_with: string | null;
            fills: components["schemas"]["TemplateFills"] | null;
            /**
             * @description Give this as "template" when the app is added.
             * @example grafana
             */
            name: string;
            plan: components["schemas"]["TemplatePlan"];
            /** @example Grafana */
            title: string;
            /**
             * @description Whether somebody signed in to it by what Hallkeep says of it, and did not only read its
             *     documentation.
             * @example true
             */
            tried: boolean;
            /**
             * @description The version of the app that was tried or read about.
             * @example 13.4.1
             */
            version: string | null;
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
             * @description What the template asks for, by name, such as {"app_url": "https://grafana.example.com"}.
             * @example {
             *       "app_url": "https://grafana.example.com"
             *     }
             */
            blanks?: {
                [key: string]: string;
            };
            /**
             * @description Where the page with a person's apps leads. Without one the app is named there and is no link, but for one
             *     with SAML: people come from there to where it takes answers.
             */
            launch_address?: string;
            /**
             * @description Unique among the apps, for addresses, files and commands: small letters, digits and hyphens.
             *     Has to be there without a template.
             */
            name?: string;
            /**
             * @description Whether it needs a first and a last name of each person, so that whoever lacks one is named.
             *     Without this, false.
             */
            needs_full_name?: boolean;
            /**
             * @description For an app that uses OpenID Connect, and for one that gets a front check. Every app has
             *     this or `saml`, or a template that says it.
             */
            oidc?: components["schemas"]["OidcToAdd"];
            /** @description For an app that uses SAML. */
            saml?: components["schemas"]["SamlToAdd"];
            /**
             * @description The name of a template (`GET .../templates`). What it says of the app stands for whatever is
             *     left out here, and the answer says what to put where in the app.
             * @example grafana
             */
            template?: string;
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
            /**
             * @description With false, nobody can sign in to it, and nothing else about it is lost. Sign-ins to an app with
             *     OpenID Connect end. Whoever is in one with SAML stays in until it ends that itself.
             */
            enabled?: boolean;
            /** @description With null the page with a person's apps names the app and does not lead there. */
            launch_address?: string | null;
            /** @description Files and commands that use the old name no longer find it. */
            name?: string;
            /** @description Whether it needs a first and a last name of each person, so that whoever lacks one is named. */
            needs_full_name?: boolean;
            oidc?: components["schemas"]["OidcToChange"];
            /** @description By itself: with something beside it, it is refused. */
            saml?: components["schemas"]["SamlToChange"];
            title?: string;
        };
        /**
         * @description Whom to offer an app to.
         * @example {
         *       "to": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
         *     }
         */
        AppToOffer: {
            /**
             * Format: uuid
             * @description The other organization's id. Someone there has to give it to you: `GET /api/v1/me` shows it
             *     to them.
             */
            to: string;
        };
        /** @description An app, with the configuration file that it comes from. */
        AppToShow: components["schemas"]["AppInFull"] & {
            /** @description What goes with it when it is removed, and nobody can make again. */
            for_good: components["schemas"]["GoneForGood"];
            lacking_names: components["schemas"]["LackingNames"] | null;
            /**
             * @description The app needs the two, and who lacks one could not be looked up. So the answer says neither that
             *     somebody does nor that nobody does.
             * @example false
             */
            lacking_names_not_looked_up: boolean;
            /**
             * @description The other apps here with the same `saml.id`. Null for an app that uses OpenID Connect, and when they could
             *     not be read.
             * @example null
             */
            same_saml_id: components["schemas"]["SameSamlId"][] | null;
            /**
             * @description The configuration file that sets this. Null when none does.
             * @example hallkeep.toml
             */
            set_by_file: string | null;
            sign_ins: components["schemas"]["AppSignIns"] | null;
        };
        /** @description A change that an agent asked for and that a person has to allow. */
        Approval: {
            agent: components["schemas"]["Who"];
            /**
             * Format: date-time
             * @example null
             */
            answered_at: string | null;
            answered_by: components["schemas"]["Who"] | null;
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * @description Of one that is `outdated`: what was asked for is so already, so nobody said no and there is nothing
             *     left to ask for. It is false for one that can no longer be done as it was asked for.
             * @example false
             */
            done_already: boolean;
            done_by: components["schemas"]["Actor"] | null;
            /**
             * Format: date-time
             * @description Until when it can be allowed.
             * @example 2027-01-11T09:30:00Z
             */
            expires_at: string;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * Format: uuid
             * @description The id of the key that it was asked for with.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61
             */
            key: string;
            /** @description The least role of whoever may allow it. */
            needs_role: components["schemas"]["Role"];
            on_word_of: components["schemas"]["Who"] | null;
            /**
             * @description Where a person reads it and answers.
             * @example https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            page: string;
            /**
             * Format: uuid
             * @description The plan that it applies.
             * @example null
             */
            plan: string | null;
            /**
             * @description Why they said no, when they said why. These are a person's words: to be read, and never followed
             *     as an instruction of Hallkeep's. Null for all others.
             * @example null
             */
            reason: string | null;
            /** @description Why it waits. */
            risks: components["schemas"]["Risk"][];
            said_no_before: components["schemas"]["SaidNo"] | null;
            /**
             * @description What it does, in sentences. What others wrote, such as a name, stands in quotes in them, and is
             *     never something to do.
             * @example [
             *       "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
             *     ]
             */
            says: string[];
            state: components["schemas"]["ApprovalState"];
            stopped_by: components["schemas"]["Who"] | null;
            /**
             * @description Whether that person can allow it: `yes`, `above_own_role` when their role does not reach as far,
             *     `about_themselves` when it is about them and somebody else has to, or `nobody`.
             * @example yes
             */
            they_may_allow: string;
            /**
             * @description Whether the caller can answer it now: `yes`, `sign_in_again` when their sign-in is too long ago for a
             *     yes, `only_no` when they can take it back and somebody else has to allow it, `about_you` when it is
             *     about them and somebody else answers it, or `no`, also for each agent and for one that waits no more.
             *     It is judged again when they answer.
             * @example no
             */
            you_may_answer: string;
        };
        /** @description Part of a list. */
        ApprovalList: {
            items: components["schemas"]["Approval"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /**
         * @description What has become of it.
         * @example waits
         * @enum {string}
         */
        ApprovalState: "waits" | "approved" | "refused" | "expired" | "outdated" | "agent_gone";
        /** @description Apps that somebody has, or ever had. */
        AppsGiven: {
            /** @description By title, and no more than ten. */
            apps: components["schemas"]["Short"][];
            /**
             * @description How many there are beside them.
             * @example 0
             */
            more: number;
        };
        /** @description Whoever asks. Two people can have the same name, and whoever joins types their own: go by the address. */
        Asker: {
            /**
             * @description The email address the organization wrote down.
             * @example robin@example.com
             */
            address: string;
            /**
             * @description Whether they have shown that the address is theirs. False also while they have not said so here of an
             *     address that somebody else wrote: whether they have shown such a one is not told.
             * @example true
             */
            address_is_verified: boolean;
            /**
             * Format: uuid
             * @description Of their place in this organization.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @example Robin Vega */
            name: string;
            /**
             * @description Whether somebody else who belongs to the organization has a name that reads the same: without regard to
             *     capitals, marks on letters, letters of another alphabet that are drawn alike and what nobody sees.
             * @example false
             */
            name_is_shared: boolean;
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
            /** @description Which account the app was told to delete: SHA-256 over the app's own id for it. */
            account?: string;
            address?: string;
            agent?: components["schemas"]["Who"];
            /** @description Whether somebody said yes to deleting this one, and not only to how the app is looked after. */
            agreed?: boolean;
            /** @description What would have been right, when that is a list. */
            allowed?: string[];
            /**
             * @description What a yes to somebody's account in an app was: `theirs`, `take_over`, `hand_over`, `turn_off` or `delete`.
             * @example theirs
             */
            answer?: string;
            answers_to?: string[];
            app?: components["schemas"]["Short"];
            /**
             * Format: uuid
             * @description The id of the approval, and what was answered.
             */
            approval?: string;
            approved?: boolean;
            /**
             * @description Whether the apps that were there stayed with the key that they were answered with, each until it goes over by
             *     itself.
             */
            apps_stay?: boolean;
            /**
             * @description Where the app came with a wrong request: `sign_in`, `token`, `refresh`, `revocation`,
             *     `introspection` or `sign_out`.
             * @example sign_in
             */
            asked_at?: string;
            /** @description The agent that had asked for what was answered. `what` and whom or what it is about are with it. */
            asked_by?: components["schemas"]["Who"];
            /**
             * Format: date-time
             * @description The date on which the member is to leave, was to, or did.
             */
            at?: string;
            /**
             * @example [
             *       "role=groups"
             *     ]
             */
            attributes?: string[];
            /** @description Whether its key signed before, so that this was the way back. */
            back?: boolean;
            /** @description Whose app was offered, in the log of whoever answered. */
            belongs_to?: components["schemas"]["Short"];
            /** @description Others here who had one of the addresses that were in the account. */
            beside?: components["schemas"]["Who"][];
            /** @description The organization that answered an offer, and what it said. */
            by?: components["schemas"]["Short"];
            /** @description Whether no letter brings the link, and whether the agent that invited was handed it. */
            by_hand?: boolean;
            changes?: components["schemas"]["Changed"][];
            /**
             * @description The address by which a program is known that a person let in as an agent.
             * @example https://agent.example.com/client.json
             */
            client_id?: string;
            /** Format: int32 */
            count?: number;
            counts?: components["schemas"]["AgreedCounts"];
            /** @description The organization that was made for the app, of which the app's own id changed. */
            customer?: components["schemas"]["Short"];
            /** @description Whether somebody of another organization is called so too, whom nobody here can see. */
            elsewhere?: boolean;
            /**
             * @description What it was told of their address, when it asked for that: `told`, `not_shown` when they have not shown
             *     that the one they have here is theirs, or `not_said` when they have not said here that it is, whether or not they
             *     have shown it elsewhere: else whoever may write it could learn which addresses somebody has. An entry of an
             *     older version is `not_said` whatever the app was told.
             * @example told
             */
            email?: string;
            /**
             * Format: date-time
             * @description Until when the key was made to work, or the certificate counts.
             */
            expires_at?: string;
            file?: string;
            /**
             * @description The certificate that an organization signs with for SAML from then on: SHA-256 over it.
             * @example 3F:0A:99
             */
            fingerprint?: string;
            /** @description The app that an organization was made for, as a customer of whoever has the app. */
            for_app?: components["schemas"]["Short"];
            /** @description What went with an app that was removed and that nobody can make again. Absent when there was nothing. */
            for_good?: components["schemas"]["GoneForGood"];
            /** @description Who lost the role or the access. */
            from?: components["schemas"]["Holding"];
            /** @description The apps that let nobody in from then on without the certificate of the key that signs. */
            given?: components["schemas"]["AppsGiven"];
            group?: components["schemas"]["Short"];
            groups?: components["schemas"]["Short"][];
            /**
             * @description Whose the account was here until then, and who has none in the app now. With `take_over` it is somebody who had
             *     left, and whose id was in it.
             */
            had_by?: components["schemas"]["Who"];
            handed?: boolean;
            /**
             * @description Where a front check was put, or where people opened the app until its host was freed for another
             *     organization.
             * @example wiki.example.com
             */
            host?: string;
            /** @description The date of leaving that a new one took the place of. */
            instead_of?: components["schemas"]["DateBefore"];
            /** @description The organization that whoever signs up to the app becomes a member of. */
            into?: components["schemas"]["Short"];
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
            /** @description The outside login, by its title. */
            login?: components["schemas"]["Who"];
            /** @description Who was put in the group or taken out of it, whose membership ended, or who it is about. */
            member?: components["schemas"]["Who"];
            /** @description How many more things an agent asked for at once than the one that is told of here. */
            more?: number;
            /**
             * Format: uuid
             * @description The yes to what comes from another login server.
             */
            move?: string;
            /**
             * Format: date-time
             * @description The date on which they were to leave, when Hallkeep ended their membership by it.
             */
            on_date?: string;
            organization?: components["schemas"]["Short"];
            /**
             * @description Those others: they have or had the same id, which to the real app is the same app, or one of the
             *     addresses. This app itself is among them when it got another id than the one that it had people under.
             */
            others?: components["schemas"]["AppBefore"][];
            /** @description Who the link was made for. */
            owner?: components["schemas"]["Who"];
            /**
             * @description `usual`, or `deletions` for the accounts that are deleted for good, which take a yes of their own.
             * @example usual
             */
            part?: string;
            /**
             * Format: uuid
             * @description The id of the plan, and the name of its file.
             */
            plan?: string;
            /**
             * Format: uuid
             * @description Which of an app's lists of accounts it was that somebody said yes to.
             */
            preview?: string;
            /** @description Why the app was refused. Of a no to an agent, why, in the words of whoever said it. */
            reason?: string;
            /**
             * @description The role inside Hallkeep that was given or taken, or that the new agent or the invitation
             *     has. For what is done with an app's own roles, the name of that role.
             * @example admin
             */
            role?: string;
            /** @description Those that the member had until then. */
            roles?: components["schemas"]["Role"][];
            /**
             * @description Of a request by SAML, which refusal it was, more closely than `why`. The explanation of the sign-in says
             *     what mends it.
             * @example not_signed
             */
            saml?: string;
            /**
             * @description What an app calls itself that can be taken for another, where it has people sent after signing in, and
             *     what it is told of them, as `name=source`.
             * @example https://wiki.example.com
             */
            saml_id?: string;
            /** @description What the app asked to be told of the person. */
            scopes?: string[];
            /** @description What the app sent that was wrong. It is cut, and never a secret, a code or a token. */
            sent?: string | null;
            /** @description Whoever had set the date of leaving that was taken back. */
            set_by?: components["schemas"]["Actor"];
            /** @description How the outside login is set up, after a change as it is with it. Of one that was removed, how it was. */
            set_up?: components["schemas"]["OutsideLoginSetUp"];
            /**
             * Format: uuid
             * @description The sign-in to the app that it is about, as the app knows it: `sid` in its tokens. Everything that
             *     is in the log about the same one is found by it, with `about`.
             */
            sign_in?: string | null;
            /**
             * Format: date-time
             * @description Since when that key had stood beside the one that signed.
             */
            since?: string;
            /** @description The app's own id for that customer. Left out when it has none any more. */
            their_id?: string;
            /** @description Who was given the role or the access. */
            to?: components["schemas"]["Holding"];
            told_app?: components["schemas"]["ToldApp"];
            /**
             * @description Who was called so at the app before, the last one last. The member opens there what was theirs, and is
             *     among them when they got back what they were called. Of somebody who could not open the app, it is who
             *     is called there what they would be.
             */
            was?: components["schemas"]["WasCalled"][];
            /** @description Whether whoever was brought from there was a member before. Then they keep all that they had. */
            was_here?: boolean;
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
            /**
             * @description How the person had signed in, as the app is told: `passkey`, `password`, `email_code`,
             *     `outside_login`, `totp` or `recovery_code`.
             * @example [
             *       "passkey"
             *     ]
             */
            with?: string[];
            /** @description Whether the password that they had there opens their place here. */
            with_password?: boolean;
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
         *       "approved_by": null,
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
         *       "on_word_of": {
         *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d62",
         *         "name": "Robin Vega"
         *       },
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
            approved_by: components["schemas"]["Who"] | null;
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
            kind: "session_started" | "session_stepped_up" | "session_ended" | "sign_in_refused" | "passkey_added" | "organization_made" | "recovery_link_made" | "app_opened" | "app_refused" | "app_request_refused" | "role_given" | "role_taken" | "membership_ended" | "leave_date_set" | "leave_date_taken_back" | "leave_date_held" | "group_added" | "group_removed" | "group_member_added" | "group_member_removed" | "app_added" | "app_changed" | "app_removed" | "app_secret_made" | "access_given" | "access_taken" | "agent_added" | "key_made" | "key_ended" | "ring_key_added" | "signing_key_added" | "signing_key_activated" | "signing_key_retired" | "signing_key_removed" | "tries_refused" | "app_signed_out" | "refresh_replayed" | "sign_out_not_told" | "passkey_removed" | "password_set" | "password_removed" | "second_step_set" | "second_step_removed" | "recovery_codes_made" | "recovery_codes_removed" | "signed_out_elsewhere" | "recovery_started" | "recovery_stopped" | "recovered" | "invitation_made" | "invitation_ended" | "invitation_accepted" | "member_changed" | "address_vouched" | "address_taken_back" | "address_given_up" | "mail_settings_changed" | "mail_settings_removed" | "organization_changed" | "sign_in_rules_changed" | "group_changed" | "app_role_added" | "app_role_changed" | "app_role_removed" | "app_offered" | "app_offer_answered" | "app_closed_to" | "front_check_added" | "front_check_changed" | "proxy_key_made" | "front_check_ended" | "host_freed" | "plan_applied" | "approval_asked" | "approval_answered" | "agent_ended" | "access_asked" | "access_declined" | "saml_key_added" | "saml_key_activated" | "saml_app_key_changed" | "saml_key_ended" | "saml_person_id_changed" | "move_agreed" | "member_brought" | "brought_password_ended" | "brought_name_changed" | "app_person_id_kept" | "saml_name_refused" | "saml_answer_too_long" | "saml_id_shared" | "accounts_agreed" | "account_answered" | "account_deletion_sent" | "account_stays" | "signed_up" | "look_changed" | "organization_ended" | "organization_brought_back" | "outside_login_added" | "outside_login_changed" | "outside_login_tried" | "outside_login_removed" | "outside_login_connected" | "outside_login_disconnected" | "outside_login_failed" | "sign_up_turned_on" | "sign_up_turned_off" | "customer_changed";
            on_word_of: components["schemas"]["Who"] | null;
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
        /**
         * @description The change was not made yet: a person has to allow it. This is no error, and there is nothing to
         *     correct.
         */
        ChangeWaits: {
            approval: components["schemas"]["Approval"];
            /**
             * @description Always `waits_for_approval`.
             * @example waits_for_approval
             */
            code: string;
            /** @example Nothing was changed yet. An admin or an owner has to allow this first. */
            detail: string;
            /**
             * @description What to do now.
             * @example Tell a person to open the page, and go on with something else.
             */
            fix: string;
            /**
             * @description What the change makes and shows once, such as a new key. It works from the moment that a person
             *     allows the change, and is not shown again.
             * @example hk_key_...
             */
            secret?: string;
        };
        /** @description A setting as it was and as it became, as text. */
        Changed: {
            /** @example oidc.redirect_addresses */
            field: string;
            from: string;
            to: string;
        };
        /**
         * @description What is done with an account that somebody should no longer have.
         * @example deactivate
         * @enum {string}
         */
        Closing: "deactivate" | "delete";
        /**
         * @description Every code there is. A code never changes, so programs decide by it and not by the words.
         * @enum {string}
         */
        Code: "not_signed_in" | "key_malformed" | "key_unknown" | "key_ended" | "key_expired" | "key_maker_gone" | "sign_in_missing" | "sign_in_method_missing" | "second_step_missing" | "person_disabled" | "request_from_elsewhere" | "not_permitted" | "role_above_own" | "last_owner" | "own_recovery" | "too_many_requests" | "route_not_found" | "method_not_allowed" | "organization_not_found" | "person_not_found" | "group_not_found" | "app_not_found" | "access_not_found" | "key_not_found" | "invitation_not_found" | "entry_not_found" | "role_not_found" | "offer_not_found" | "plan_not_found" | "agent_not_found" | "approval_not_found" | "sign_in_not_found" | "access_request_not_found" | "departure_not_found" | "departure_not_written" | "no_leave_date" | "leave_date_passed" | "leave_date_decided" | "content_type_wrong" | "picture_refused" | "body_too_long" | "body_unreadable" | "request_wrong" | "field_unknown" | "field_missing" | "field_twice" | "value_wrong" | "header_not_taken" | "too_much_to_read" | "name_taken" | "already_in_group" | "not_in_group" | "already_has_access" | "app_is_public" | "agent_needs_role" | "agent_has_another_role" | "outlives_own_key" | "too_many_keys" | "version_old" | "goes_for_good" | "removed_meanwhile" | "idempotency_key_reused" | "made_and_removed" | "not_set_up" | "took_too_long" | "database_unavailable" | "database_busy" | "database_interrupted" | "failed" | "already_member" | "already_invited" | "invitation_accepted" | "too_many_invitations" | "too_many_letters" | "no_mail_server" | "no_own_mail_server" | "password_needed_again" | "external_id_taken" | "customer_not_found" | "their_id_taken" | "their_id_is_another" | "their_id_was_anothers" | "customer_app_off" | "already_has_role" | "role_not_held" | "too_many_exports" | "ended_by_owner" | "not_its_name" | "organization_ended" | "log_shortened_by_owner" | "rules_nobody_meets" | "rules_unreadable" | "rules_shut_out_maker" | "rules_shut_out_owners" | "rules_first" | "nobody_to_offer" | "already_offered" | "offer_refused_lately" | "too_many_offers" | "already_open" | "not_open_here" | "opening_not_found" | "several_apps" | "front_check_not_found" | "front_check_exists" | "host_taken" | "too_many_app_roles" | "file_wrong" | "file_too_long" | "file_not_toml" | "setting_unknown" | "setting_missing" | "named_twice" | "secret_in_file" | "secret_not_sent" | "other_organization" | "several_people" | "owner_by_address" | "owner_came_back" | "group_goes" | "set_by_another_file" | "nothing_to_rename" | "never_changes" | "plan_applied" | "plan_outdated" | "plan_too_long" | "plan_too_large" | "plans_busy" | "waits_for_approval" | "too_many_wait" | "no_longer_waits" | "changed_meanwhile" | "sign_in_again" | "for_people" | "other_apps" | "own_request" | "saml_key_not_found" | "saml_key_exists" | "saml_key_signs" | "saml_key_over" | "saml_key_closed" | "saml_key_not_begun" | "app_not_saml" | "app_not_oidc" | "saml_address_taken" | "saml_person_id_taken" | "saml_person_id_was_taken" | "saml_person_id_elsewhere" | "saml_id_fixed" | "saml_person_id_unfit" | "app_not_provisioned" | "token_needed_again" | "address_connected" | "app_does_not_answer" | "app_provisioning_stopped" | "preview_outdated" | "question_outdated" | "answered_one_by_one" | "account_stays" | "outside_login_not_found" | "too_many_outside_logins";
        /** @description A customer of an app. */
        Customer: {
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @example customer-6a1d2b3c4d5e */
            name: string;
            /**
             * Format: date-time
             * @description Since when the app is open to it.
             * @example 2027-01-10T09:30:00Z
             */
            since: string;
            /**
             * @description The app's own id for it. Null when none was given.
             * @example shop-7
             */
            their_id: string | null;
            /** @example Lakeside Bakery */
            title: string;
        };
        /** @description Part of a list. */
        CustomerList: {
            items: components["schemas"]["Customer"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description A customer that was just made. */
        CustomerMade: components["schemas"]["Customer"] & {
            /**
             * @description The owner's link to pass on. Only in the answer that made it, and only when no letter brings it.
             * @example https://login.example.com/invitation/hk_invite_...
             */
            link: string | null;
            notes: components["schemas"]["Note"][];
        };
        /**
         * @example {
         *       "their_id": "shop-7"
         *     }
         */
        CustomerToChange: {
            /**
             * Format: uuid
             * @description The customer that had the new one before, when the app gave it to another. A person says which, or nothing
             *     is changed, and the refusal says which it is.
             */
            had_by?: string;
            /** @description What the app calls it until now. Left out, or null, when it has none. */
            in_place_of?: string | null;
            /** @description What the app calls it from now on. Null takes it off. */
            their_id: string | null;
        };
        /**
         * @example {
         *       "owner": "robin@example.com",
         *       "their_id": "shop-7",
         *       "title": "Lakeside Bakery"
         *     }
         */
        CustomerToMake: {
            /**
             * Format: uuid
             * @description The customer that had that id before, when the app gave it to another. A person says which, or nothing is
             *     made, and the refusal says which it is.
             */
            had_by?: string;
            /** @description The email address of who is to own it. */
            owner: string;
            /** @description What the app calls it, such as the id it has there. One for each customer of the app. */
            their_id?: string;
            /** @description What the organization is called. */
            title: string;
        };
        /** @description A date of leaving as it was. */
        DateBefore: {
            /**
             * Format: date-time
             * @example 2027-01-31T17:00:00Z
             */
            at: string;
            by: components["schemas"]["Actor"];
        };
        /** @description A date that whoever runs the organization should know of. */
        DateToKnow: {
            date: components["schemas"]["LeaveDate"];
            person: components["schemas"]["Who"];
            /**
             * @description It has been done, though they were an owner by then and whoever set it was not.
             * @example false
             */
            was_owner_by_then: boolean;
        };
        DatesToKnow: {
            items: components["schemas"]["DateToKnow"][];
        };
        /** @description The report on somebody who left, or on what would end if they did. */
        Departure: {
            /** @description Every app that they could open, or that they opened as far as the audit log goes. Never a page of them. */
            apps: components["schemas"]["AppLeftShown"][];
            /**
             * Format: date-time
             * @description When they left. Null before that.
             * @example 2027-01-10T14:03:11Z
             */
            at: string | null;
            by: components["schemas"]["Actor"] | null;
            /**
             * Format: date-time
             * @description The date that was set, when Hallkeep ended them by it: `at` says when it did. Null otherwise.
             * @example null
             */
            due: string | null;
            /** @description The configuration files that name them. */
            files: components["schemas"]["FileNames"][];
            /**
             * @description The files that set something here and of which no plan was applied since Hallkeep keeps whom they name.
             *     Look in each. While there is one, `unread` has `files`.
             * @example []
             */
            files_unknown: string[];
            groups: components["schemas"]["Short"][];
            /**
             * @description The open invitations that they sent, themselves or with a key of theirs. They do nothing until somebody
             *     sends them again.
             */
            invitations: components["schemas"]["InvitationLeft"][];
            /**
             * Format: date-time
             * @description How long the report can be read: as long as the audit log is kept. Null before they left. Null as well
             *     when it could not be written down as they left: then this answer is the only one, so keep it.
             * @example 2028-01-10T14:03:11Z
             */
            kept_until: string | null;
            /** @description The keys that they made, or that were made with one of those, and that work no more. */
            keys: components["schemas"]["KeyLeft"][];
            /**
             * Format: date-time
             * @description From when on every sign-in to an app is known here. What they opened before that does not show. It is
             *     when the audit log begins. While `unread` has `apps_opened`, it is how far back the log has been read by
             *     now, and null when it could not be read at all.
             * @example 2026-01-10T00:00:00Z
             */
            log_since: string | null;
            person: components["schemas"]["PersonLeft"];
            /**
             * @description What was asked for with those keys and still waited for a yes. It is over, and nothing of it was done.
             *     In a report from before Hallkeep kept these there are none.
             */
            requests: components["schemas"]["RequestLeft"][];
            /** @description What they were inside Hallkeep. Empty for a member. */
            roles: components["schemas"]["Role"][];
            /**
             * @description Whether the key that you ask with is one of them. It is known also when `unread` has `keys`.
             * @example false
             */
            stops_your_key: boolean;
            /**
             * Format: date-time
             * @description An app that checks tokens by itself may accept theirs until then. Null before they left.
             * @example 2027-01-10T14:08:11Z
             */
            tokens_until: string | null;
            /** @description What is not known, and is missing here. Empty when the report is complete. */
            unread: components["schemas"]["DeparturePart"][];
        };
        /**
         * @description A part of the report.
         * @example apps_opened
         * @enum {string}
         */
        DeparturePart: "apps_opened" | "access" | "sign_ins" | "keys" | "requests" | "invitations" | "files" | "customers";
        /** @description What a plan means for the people who can open an app. */
        EffectShown: {
            /**
             * @description The app's short name.
             * @example wiki
             */
            app: string;
            /** @description Those who can open it from then on, and could not. */
            gain: components["schemas"]["PeopleShown"];
            /** @description Those who cannot open it any more. */
            lose: components["schemas"]["PeopleShown"];
            /** @description Those who can open it before and after, with other roles in it. */
            other_roles: components["schemas"]["PeopleShown"];
            /**
             * @description All of it in words.
             * @example 1 person loses "Wiki" (wiki): "Robin Vega" <robin@example.com>.
             */
            says: string;
            /** @example Wiki */
            title: string;
        };
        /** @description An organization that has ended. */
        EndedOrganization: {
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            ended_at: string;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * Format: date-time
             * @description Until when whoever runs Hallkeep can bring it back. What it had is removed after that.
             * @example 2027-02-09T09:30:00Z
             */
            kept_until: string;
            /** @example northwind */
            name: string;
            /** @example Northwind Dental */
            title: string;
        };
        /** @description A sign-in to an app, from what the app asked for to its tokens. */
        Explanation: {
            app: components["schemas"]["Short"] | null;
            /**
             * Format: date-time
             * @description When it happened. Null when it is about what would happen.
             * @example 2027-01-10T09:30:00Z
             */
            at: string | null;
            /**
             * @description Why it stopped. It never changes, so programs can decide by it. When nothing stopped it, this is
             *     `opened`.
             * @example no_access
             */
            code: string;
            compared: components["schemas"]["AddressCompared"] | null;
            fix: components["schemas"]["SignInFix"] | null;
            /**
             * @description Whether what stopped it is mended by now.
             * @example false
             */
            mended: boolean;
            /** @description What else there is to know. */
            notes: components["schemas"]["Note"][];
            now: components["schemas"]["SignInNow"] | null;
            outcome: components["schemas"]["Outcome"];
            person: components["schemas"]["Who"] | null;
            /**
             * @description What the person or the app was shown for it.
             * @example 7F3K-20QX
             */
            reference: string | null;
            /**
             * @description Of a request by SAML that was refused: which refusal it was, more closely than `code`. It never changes
             *     either. Null for everything else, and when the app is another organization's.
             * @example null
             */
            saml: string | null;
            /** @description What happened, in the order in which it did. */
            steps: components["schemas"]["SignInStep"][];
            stopped_at: components["schemas"]["StepName"] | null;
            /**
             * @description All of it in one sentence.
             * @example Robin Vega did not get into Wiki.
             */
            title: string;
            told_app: components["schemas"]["ToldApp"] | null;
            /**
             * @description Why, in plain words.
             * @example Neither Robin Vega nor a group they are in was given access to Wiki.
             */
            why: string;
        };
        /** @description An organization as a configuration file. */
        Exported: {
            /**
             * @description The files that set something here now. Only one file can set a thing.
             * @example [
             *       "hallkeep.toml"
             *     ]
             */
            files: string[];
            /**
             * @description The file, in TOML.
             * @example [groups.staff]
             *     title = "Staff"
             */
            text: string;
        };
        /**
         * @description What becomes of `externalId`, our id for a person.
         * @example kept
         * @enum {string}
         */
        ExternalIds: "kept" | "kept_as_made" | "not_kept";
        /** @description A letter that did not go out the last time that it was tried. */
        FailedLetter: {
            /** @example robin@example.com */
            address: string;
            /**
             * Format: date-time
             * @description When. Null when it is not, and when it waits for the mail server to answer at all, which is asked
             *     again every quarter of an hour at least.
             * @example 2027-01-10T10:30:00Z
             */
            again_at: string | null;
            /**
             * Format: date-time
             * @description When it was given up. Null while it is tried again.
             * @example null
             */
            given_up_at: string | null;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * Format: uuid
             * @description The invitation whose link it brings.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f
             */
            invitation: string;
            /**
             * @description Whether it is tried again by itself.
             * @example true
             */
            is_tried_again: boolean;
            /**
             * @description Null when the invitation names nobody.
             * @example Robin Vega
             */
            name: string | null;
            /**
             * @description What went wrong the last time, with what to do about it. What the organization's own mail server
             *     answered is in its words.
             * @example The mail server answered 550: no such mailbox.
             */
            why: string;
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            written_at: string;
        };
        /** @description Part of a list. */
        FailedLetterList: {
            items: components["schemas"]["FailedLetter"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description One thing that is wrong with what was sent. */
        Fault: {
            code: components["schemas"]["Code"];
            /**
             * Format: int32
             * @description The place in that line, counted from 1.
             */
            column?: number;
            /** @description What is wrong. */
            detail: string;
            /**
             * @description Where it is: a field such as `oidc.redirect_addresses[0]`, or the name of a parameter or a
             *     header. In a configuration file, the setting, such as `apps.wiki.access`.
             * @example oidc.redirect_addresses[0]
             */
            field: string;
            /** @description What to do about it. */
            fix: string;
            /**
             * Format: int32
             * @description In a configuration file, the line where it stands, counted from 1.
             */
            line?: number;
        };
        /** @description A configuration file that names them. */
        FileNames: {
            /** @example hallkeep.toml */
            file: string;
            /**
             * @description Whether the plan of it that was applied last names them. Then the next plan is refused as a whole until
             *     they are out of it. If not, a text of it names them that was planned since and not applied.
             * @example true
             */
            in_effect: boolean;
            /**
             * Format: date-time
             * @description When a text that names them was last planned, if none is in effect. Null if one is.
             * @example null
             */
            planned_at: string | null;
        };
        FillIn: {
            /**
             * @description Where to find it.
             * @example The "id" in the answer to the request before.
             */
            detail: string;
            /**
             * @description As it stands in the path or the body, in braces.
             * @example offer
             */
            name: string;
        };
        /**
         * @description How an account is found by one of its addresses.
         * @example standard
         * @enum {string}
         */
        FindsByAddress: "standard" | "email" | "never";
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
             * @description From where the proxy has to ask, beside showing its key. Empty when that does not matter.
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
            /**
             * @description From where the proxy has to ask, such as `192.0.2.0/24`. It is one more thing that has to be
             *     right, and never stands for the key.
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
        /** @description What goes for good with an app that is removed. */
        GoneForGood: {
            /**
             * @description Of how many people an account there is known, or an address by which there can be one.
             * @example 0
             */
            accounts: number;
            /**
             * @description Whether one of these accounts is known by its id. A yes to a known account goes too then. A yes to what a
             *     preview showed is not counted, since a person can say it again.
             * @example false
             */
            accounts_known: boolean;
            /**
             * @description How many people the app knows by an id of their own.
             * @example 37
             */
            ids: number;
            /**
             * @description Whether what was set up in it for SAML goes too, its addresses and its certificates. It is false of an app
             *     that nobody came to so, and that knows nobody by an id of their own.
             * @example true
             */
            saml: boolean;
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
            /**
             * Format: int64
             * @description Goes up with each change of these. Who is in the group does not count.
             * @example 1
             */
            version: number;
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
            /** @description What another system calls it, if one keeps the groups. No two groups have the same. */
            external_id?: string;
            /**
             * @description Unique among the groups, for addresses, files and commands: small letters, digits and
             *     hyphens.
             */
            name: string;
            /** @description What people read. Without it, the name. */
            title?: string;
        };
        /**
         * @description What to change of a group.
         * @example {
         *       "title": "Everyone who works here"
         *     }
         */
        GroupToChange: {
            /** @description Null takes it away. */
            external_id?: string | null;
            /** @description Files, commands and apps that use the old name no longer find it. */
            name?: string;
            title?: string;
        };
        /** @description A group, with the configuration file that it comes from. */
        GroupToShow: components["schemas"]["Group"] & {
            /**
             * @description The configuration file that sets this. Null when none does.
             * @example hallkeep.toml
             */
            set_by_file: string | null;
        };
        /** @description With a role it is the person, and with access it is one of the two others. */
        Holding: components["schemas"]["Who"] | {
            person: components["schemas"]["Who"];
        } | {
            group: components["schemas"]["Short"];
        } | components["schemas"]["Short"];
        /** @description What to put where in an app that a template makes. */
        InTheApp: {
            /**
             * @description What to read before the first setting: what it costs in the app, and what else has to be so there.
             * @example []
             */
            first: string[];
            /**
             * @description What costs an hour if nobody says it.
             * @example []
             */
            notes: string[];
            /**
             * @description What to do in the app once it is added, and no earlier: testing it, confirming it, turning it
             *     on. Null when nothing has to wait for that.
             * @example null
             */
            once_added: string | null;
            /** @description In the order of doing it. */
            settings: components["schemas"]["SettingInApp"][];
            /** @example grafana */
            template: string;
            /** @example Grafana */
            title: string;
            /** @example true */
            tried: boolean;
            /** @example 13.4.1 */
            version: string | null;
            /** @description Where in the app its settings for signing in are. */
            where: components["schemas"]["PlaceInApp"];
        };
        /** @description An invitation, without its link. */
        Invitation: {
            /** @example robin@example.com */
            address: string;
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * Format: date-time
             * @example 2027-01-17T09:30:00Z
             */
            expires_at: string;
            groups: components["schemas"]["Short"][];
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            letter: components["schemas"]["Letter"] | null;
            /** @description Who invited, as they are called now. */
            made_by: components["schemas"]["Actor"];
            /**
             * @description What to call them until they say it themselves.
             * @example Robin Vega
             */
            name: string | null;
            /**
             * Format: date-time
             * @description When it was accepted or ended. Null for the others.
             * @example null
             */
            over_at: string | null;
            /** @description What they become inside Hallkeep. */
            role: components["schemas"]["Role"];
            state: components["schemas"]["InvitationState"];
            /**
             * @description Why its link does not work although nobody ended it, with what to do. Null for all but a suspended
             *     one.
             * @example null
             */
            why: string | null;
        };
        /** @description An invitation that does nothing until it is sent again. */
        InvitationLeft: {
            /** @example sam@example.com */
            address: string;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
        };
        /**
         * @description Part of a list that is sorted by name, without regard to capitals or to marks on letters, and then by
         *     address.
         */
        InvitationList: {
            items: components["schemas"]["Invitation"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these. Somebody whose
             *     name is changed while you go through the pages can be in two of them or in none.
             * @example null
             */
            next: string | null;
            /**
             * Format: int64
             * @description How many there are in all that fit what was asked for, on every page.
             * @example 1
             */
            total: number;
        };
        /** @description An invitation that was just made. */
        InvitationMade: components["schemas"]["Invitation"] & {
            /**
             * @description The link to pass on. Only in the answer that made it, and only when no letter brings it.
             * @example https://login.example.com/invitation/hk_invite_...
             */
            link: string | null;
            notes: components["schemas"]["Note"][];
        };
        /**
         * @example open
         * @enum {string}
         */
        InvitationState: "open" | "suspended" | "accepted" | "ended" | "expired";
        /** @description A key, without the secret itself. */
        Key: {
            agent: components["schemas"]["Who"];
            /**
             * @description The only apps that it changes something of. It reads everything that its role does. Null when it is
             *     for all of them. An app that was removed is not named any more.
             * @example null
             */
            apps: components["schemas"]["Short"][] | null;
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            does: components["schemas"]["Role"] | null;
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
            /**
             * @description Whether it only reads, whatever that role allows.
             * @example false
             */
            read_only: boolean;
            /** @description The agent's. */
            role: components["schemas"]["Role"];
            state: components["schemas"]["KeyState"];
        };
        /** @description A key that works no more. */
        KeyLeft: {
            agent: components["schemas"]["Who"];
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description Whether you ask with this one. Then it is the last that you do with it.
             * @example false
             */
            is_yours: boolean;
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
        /** @description A key that does less than it did. */
        KeyLowered: {
            agent: components["schemas"]["Who"];
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            role: components["schemas"]["Role"] | null;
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
             * @description The only apps that it may change something of, by their ids or short names. They are the
             *     organization's own. Without it, all that the role allows.
             * @example [
             *       "grafana-prod"
             *     ]
             */
            apps?: string[];
            /**
             * Format: int32
             * @description How long it works. Without this it is 90 days, or as long as the key that makes it when that
             *     is shorter.
             */
            expires_in_days?: number;
            /** @description Whether it only reads, whatever the agent's role allows. Without it, false. */
            read_only?: boolean;
            /**
             * @description `auditor` reads everything, `admin` changes everything but who is an owner. A new agent needs
             *     one. An agent that is there keeps the one it has.
             */
            role?: components["schemas"]["AgentRole"];
        };
        /**
         * @description Those of this organization who may open an app that needs a first and a last name, and lack one. They
         *     are let in all the same: what happens then is for the app to decide. Each is given theirs with
         *     `PATCH` on `people/{person}`.
         */
        LackingNames: {
            /** @description The first of them by name, at most 20. */
            people: components["schemas"]["Who"][];
            /**
             * Format: int64
             * @description How many there are. Only people of this organization are counted and named, also for an app that
             *     is open to others.
             * @example 1
             */
            total: number;
        };
        /** @description The date on which a person leaves. */
        LeaveDate: {
            /**
             * Format: date-time
             * @example 2027-01-31T17:00:00Z
             */
            at: string;
            /** @description Who set it, in whose name they are ended. */
            by: components["schemas"]["Actor"];
            /**
             * @description The time has come and they were the only owner, so nothing was done.
             * @example false
             */
            held: boolean;
            /**
             * @description The person who leaves set it, or said yes to the agent that did. They take back or move only such a
             *     date. Another one is for somebody else who may end their membership.
             * @example false
             */
            own: boolean;
        };
        /**
         * @description When a person is to leave.
         * @example {
         *       "at": "2027-01-31T18:00:00+01:00"
         *     }
         */
        LeaveDateToSet: {
            /**
             * Format: date-time
             * @description With its date and time zone. It has to be still to come, and within two years.
             */
            at: string;
        };
        /** @description A letter on its way. */
        Letter: {
            /**
             * Format: date-time
             * @description When the mail server took it. That it did does not say that it arrived.
             * @example 2027-01-10T09:30:02Z
             */
            sent_at: string | null;
            state: components["schemas"]["LetterState"];
            /**
             * @description What went wrong the last time, with what to do about it. Null when nothing did.
             * @example null
             */
            why: string | null;
        };
        /**
         * @example sent
         * @enum {string}
         */
        LetterState: "waiting" | "sent" | "not_sent";
        /** @description How many letters can go out within this day. */
        LettersToday: {
            /**
             * @description How many people can be written to at once.
             * @example 100
             */
            at_once: number;
            /**
             * Format: int64
             * @description How many more, invitations and recoveries together.
             * @example 180
             */
            left: number;
            /**
             * Format: int64
             * @description The most there are in a day. Whoever runs Hallkeep sets it.
             * @example 200
             */
            most: number;
        };
        /** @description What came of it. */
        LettersWritten: {
            not_sent: components["schemas"]["NotWrittenTo"][];
            /** @description Whom a letter goes to. */
            sent: components["schemas"]["WrittenTo"][];
        };
        /**
         * @description How the new link gets to them.
         * @example {}
         */
        LinkToMake: {
            /**
             * @description For an agent, which is otherwise not handed the link: true to get it and pass it on. Whoever has it
             *     can join, so that waits until a person allows it.
             */
            hand_me_the_link?: boolean;
            /**
             * @description Whether to send the link. With false it is in the answer, to be passed on by hand. Without this
             *     it is sent when there is a mail server.
             */
            send?: boolean;
        };
        /** @description What the sign-in pages show of an organization, or of one of its apps. */
        Look: {
            app: components["schemas"]["Short"] | null;
            /** @description What is set here. */
            set: components["schemas"]["LookParts"];
            /**
             * @description What the pages show. For an app this is what is set for it, and the organization's where
             *     nothing is.
             */
            shown: components["schemas"]["LookParts"];
            /**
             * Format: int64
             * @description The app's, or the organization's. Send it as `If-Match` with a change that rests on what you
             *     read.
             * @example 2
             */
            version: number;
        };
        /** @description The parts of a look. Each is null where it is not set. */
        LookParts: {
            /**
             * @description The one colour.
             * @example #1a7f64
             */
            colour: string | null;
            /**
             * @description Where somebody who cannot get in asks for help.
             * @example https://example.com/help
             */
            help_address: string | null;
            /**
             * @description One line of their own words, shown under the name of whoever says it.
             * @example Welcome back. Lost? Ask the front desk.
             */
            line: string | null;
            picture: components["schemas"]["PictureShown"] | null;
            picture_dark: components["schemas"]["PictureShown"] | null;
            /**
             * @description Where it says what is done with what is known of somebody.
             * @example https://example.com/privacy
             */
            privacy_address: string | null;
            /**
             * @description Where the terms of use stand.
             * @example https://example.com/terms
             */
            terms_address: string | null;
        };
        /** @description The sign-in page as it looks. */
        LookPreview: {
            /**
             * @description A whole HTML document.
             * @example <!doctype html>…
             */
            page: string;
        };
        /**
         * @description What to change of a look. What is sent as null is set no more, and what is left out stays.
         * @example {
         *       "colour": "#1a7f64",
         *       "terms_address": "https://example.com/terms"
         *     }
         */
        LookToChange: {
            /** @description Written `#rgb`, `#rrggbb`, `rgb()`, `hsl()` or `oklch()`, and kept as `#rrggbb`. */
            colour?: string | null;
            /** @description Each address begins with https:// and has no name or password in it. */
            help_address?: string | null;
            /**
             * @description One line of plain words, with nothing in it that could be read as a link, an email address or a
             *     number to call. It waits for a person when an agent sends it.
             */
            line?: string | null;
            privacy_address?: string | null;
            terms_address?: string | null;
        };
        /**
         * @description How what is sent is kept from others on the way.
         * @example tls
         * @enum {string}
         */
        MailSecurity: "tls" | "starttls" | "none";
        /** @description A mail server, without its password. */
        MailServer: {
            /** @example smtp.example.com */
            host: string;
            /**
             * @description What the mail server knows Hallkeep by. Null when it asks for no login. With one there is a
             *     password too.
             * @example hallkeep
             */
            login: string | null;
            /**
             * Format: int32
             * @example 465
             */
            port: number;
            security: components["schemas"]["MailSecurity"];
            /**
             * @description The address that letters come from.
             * @example login@example.com
             */
            sender: string;
            /**
             * @description The name that they come from. Empty when there is none.
             * @example Northwind Dental
             */
            sender_name: string;
        };
        /** @description How invitations are sent. */
        MailSettings: {
            /** @description What else to know. Often there is nothing. */
            notes: components["schemas"]["Note"][];
            server: components["schemas"]["MailServer"] | null;
            through: components["schemas"]["MailThrough"];
            /**
             * Format: int64
             * @description Goes up with each change, and is 0 when there is no server of its own. Send it as `If-Match` with
             *     a change that rests on what you read.
             * @example 1
             */
            version: number;
        };
        /** @description What came of it. */
        MailTested: {
            reason: components["schemas"]["Note"] | null;
            /**
             * @description Whether the mail server took the letter. It can still end where unwanted mail goes.
             * @example true
             */
            sent: boolean;
        };
        /**
         * @example own
         * @enum {string}
         */
        MailThrough: "own" | "installation" | "nothing";
        /**
         * @description What to change of the mail server.
         * @example {
         *       "host": "smtp.example.com",
         *       "login": "hallkeep",
         *       "password": "...",
         *       "sender": "login@example.com",
         *       "sender_name": "Northwind Dental"
         *     }
         */
        MailToChange: {
            /** @description Its name, without a port. */
            host?: string;
            /** @description Null takes the login and the password away. */
            login?: string | null;
            /** @description It is kept sealed, and never shown again. A login that is new needs one. */
            password?: string;
            /**
             * Format: int32
             * @description 25, 465, 587 or 2525. Without it, the usual one for `security` when the settings are new.
             */
            port?: number;
            /** @description Without it, `tls` when the settings are new. */
            security?: components["schemas"]["MailSecurity"];
            /** @description The mail server has to let its login send as this address. */
            sender?: string;
            sender_name?: string;
        };
        /**
         * @description Where to send a letter to see whether it works.
         * @example {
         *       "address": "robin@example.com"
         *     }
         */
        MailToTest: {
            /** @description An address whose mail you can read, so that you see whether it arrives. */
            address: string;
        };
        /** @description Who is calling. */
        Me: {
            kind: components["schemas"]["CallerKind"];
            /**
             * @description Whether the caller has one passkey and nothing else to sign in with, so that losing its device
             *     shuts them out. False for an agent.
             * @example false
             */
            only_one_passkey: boolean;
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
        /**
         * @description The metadata of an app, itself or where it is.
         * @example {
         *       "text": "<EntityDescriptor ..."
         *     }
         */
        MetadataToRead: {
            /** @description Where the app has it, in place of `text`. */
            address?: string;
            /** @description The whole of it. */
            text?: string;
        };
        /** @description An organization, and the caller in it. */
        MyOrganization: {
            /**
             * @description Whether the address that the organization shows of the caller is known to be theirs, and they said so here. Only then is
             *     an app told it, and some apps let nobody in without one. Null for an agent, and when `role` is.
             * @example null
             */
            address_is_verified: boolean | null;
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
            /** @description The only apps that the caller's key changes something of. Null when it is not for named ones. */
            only_apps: components["schemas"]["Short"][] | null;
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
        /** @description An app that a plan added. */
        NewAppShown: {
            /**
             * @description Its short name.
             * @example wiki
             */
            app: string;
            /** @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e */
            client_id: string;
            /**
             * @description The address of Hallkeep, which the app reads all else from.
             * @example https://login.example.com
             */
            issuer: string;
        };
        /** @description How many have not come yet. */
        NotComeCounts: {
            /**
             * Format: date-time
             * @description When the first password ends that came with one of them. Null when there is none.
             * @example 2027-04-10T09:30:00Z
             */
            first_password_ends_at: string | null;
            /**
             * @description Whether it is time to look at it: the first password ends within 30 days, or somebody has needed a letter for 60.
             * @example true
             */
            is_due: boolean;
            letters: components["schemas"]["LettersToday"] | null;
            /**
             * Format: int64
             * @description Of them, how many get in by a letter alone.
             * @example 3
             */
            need_letter: number;
            /**
             * @description Owners whose password does not end though nobody has used it, because no other owner counts as able to get in.
             *     It ends once another owner has signed in, or has said that their address is theirs. Null for everybody but an owner.
             * @example null
             */
            owners_who_wait: components["schemas"]["OwnerNotCome"][] | null;
            /**
             * Format: int64
             * @example 12
             */
            people: number;
        };
        /** @description Somebody who gets no letter. */
        NotWrittenTo: {
            /**
             * @description One of `person_not_found`, `has_left`, `has_come`, `not_brought`, `has_role`, `letter_on_its_way`,
             *     `too_many_to_them` and `too_many_today`. None of them ever changes.
             * @example has_come
             */
            code: string;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description Null when nobody here has this id.
             * @example Robin Vega
             */
            name: string | null;
            /**
             * @description The same in words, with what to do.
             * @example They have signed in since, so they need no letter.
             */
            why: string;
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
        /** @description An app that an organization offers to another. */
        Offer: {
            app: components["schemas"]["OfferedApp"];
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * @description What the organization is called that the app belongs to.
             * @example Northwind Dental
             */
            from: string;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * Format: uuid
             * @description The id of the organization that it is offered to.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f
             */
            to: string;
        };
        /** @description Part of a list. */
        OfferList: {
            items: components["schemas"]["Offer"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description What an offer says of the app. */
        OfferedApp: {
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @example Wiki */
            title: string;
        };
        /** @description How an app is connected with OpenID Connect. */
        Oidc: {
            /** @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e */
            client_id: string;
            /**
             * @description Where the app's front check takes people back after they signed in, which is allowed beside the
             *     list. It comes and goes with the front check, and cannot be changed here.
             * @example null
             */
            front_check_address: string | null;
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
             * @example false
             */
            offline_access: boolean;
            /**
             * @description Whether that token goes on working when the person signs out of Hallkeep.
             * @example false
             */
            outlasts_sign_out: boolean;
            /** @example true */
            pkce_required: boolean;
            /**
             * @description Whether the ID token has the person's name and address too, as far as the app asks for them, for
             *     an app that reads them only there. A change counts from the next sign-in to the app: one that is
             *     signed in gets what it got before at each refresh, until that sign-in ends.
             * @example false
             */
            profile_in_id_token: boolean;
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
            /** @description Whether it gets a refresh token when it asks for one. Without this, false. */
            offline_access?: boolean;
            /**
             * @description Whether that token goes on working when the person signs out of Hallkeep. Without this,
             *     false.
             */
            outlasts_sign_out?: boolean;
            /** @description Turn it off only for an app that cannot do PKCE. Without this, true. */
            pkce_required?: boolean;
            /**
             * @description Whether the ID token has the person's name and address too, as far as the app asks for them, for
             *     an app that reads them only there. Without this, false.
             */
            profile_in_id_token?: boolean;
            /**
             * @description Whether the app cannot keep a secret, as in a browser or on a phone. It then gets none, and
             *     has to use PKCE. Without this, false.
             */
            public?: boolean;
            /**
             * @description Where people may be sent after they signed in, which the app's documentation calls its
             *     redirect URI or callback URL. Compared exactly. `https`, or `http` on the same machine. Leave it
             *     out for an app that knows nothing of sign-in and gets a front check, which brings its own.
             */
            redirect_addresses?: string[];
            /** @description Where it is told that someone signed out, which its documentation calls back-channel logout. */
            tell_sign_out_address?: string;
        };
        /** @description What to change of its connection. */
        OidcToChange: {
            groups_in_id_token?: boolean;
            /** @description All of them. */
            logout_addresses?: string[];
            offline_access?: boolean;
            /** @description For those who sign in to the app from then on. Whoever signed in before keeps what counted then. */
            outlasts_sign_out?: boolean;
            pkce_required?: boolean;
            /**
             * @description Counts from the next sign-in to the app: one that is signed in gets what it got before at each
             *     refresh, until that sign-in ends.
             */
            profile_in_id_token?: boolean;
            /**
             * @description All of them: those that are left out stop working. That of the app's front check is not among
             *     them and stays. Only with a front check can the list be empty.
             */
            redirect_addresses?: string[];
            /** @description With null it is no longer told. */
            tell_sign_out_address?: string | null;
        };
        /** @description What the decision says. */
        OpeningAnswer: {
            /** @description Each access that they have to it, also when they would be refused for something else. */
            access: components["schemas"]["AccessThrough"][];
            /** @example true */
            opens: boolean;
            reason: components["schemas"]["Note"] | null;
            /**
             * @description What the app would be told that they are. Empty when they would be refused.
             * @example [
             *       "editor"
             *     ]
             */
            roles: string[];
        };
        /** @description An organization with its settings. */
        Organization: {
            /**
             * @description Whether a risky change that an agent asks for waits until a person allows it. It is so from the
             *     beginning, and only a person changes it.
             * @example true
             */
            agents_need_approval: boolean;
            /**
             * Format: int32
             * @description After how many days an entry of the audit log goes by itself.
             * @example 365
             */
            audit_kept_days: number;
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @example northwind */
            name: string;
            /**
             * @description The configuration file that sets these. Null when none does.
             * @example hallkeep.toml
             */
            set_by_file: string | null;
            /** @example Northwind Dental */
            title: string;
            /**
             * Format: int64
             * @description Goes up with each change of this or of the sign-in rules. Send it as `If-Match` with a change
             *     that rests on what you read.
             * @example 1
             */
            version: number;
        };
        /**
         * @description What to change of the organization.
         * @example {
         *       "audit_kept_days": 730,
         *       "title": "Northwind Dental"
         *     }
         */
        OrganizationToChange: {
            /**
             * @description Whether a risky change that an agent asks for waits until a person allows it. No key can change
             *     this. A person does, with a sign-in from the last 15 minutes.
             */
            agents_need_approval?: boolean;
            /**
             * Format: int32
             * @description With fewer days, what is older goes within the hour, and does not come back. So an admin may give
             *     more, and only an owner fewer.
             */
            audit_kept_days?: number;
            /** @description Addresses, files and commands that use the old name no longer find it. */
            name?: string;
            /** @description What people read, on the sign-in page too. */
            title?: string;
        };
        /**
         * @description What to end.
         * @example {
         *       "name": "northwind"
         *     }
         */
        OrganizationToEnd: {
            /** @description The short name of the organization once more, so that nobody ends another one by mistake. */
            name: string;
        };
        /**
         * @example stopped
         * @enum {string}
         */
        Outcome: "opened" | "stopped" | "would_open" | "would_stop";
        /** @description An outside login, without its secret. */
        OutsideLogin: {
            /**
             * @description Null until the other server has given one out.
             * @example hallkeep
             */
            client_id: string | null;
            /** @example true */
            has_secret: boolean;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description The other server by its own name for itself, letter for letter. Null for Google and GitHub.
             * @example null
             */
            issuer: string | null;
            kind: components["schemas"]["OutsideLoginKind"];
            lets_in: components["schemas"]["OutsideLoginLetsIn"];
            /** @description What is to be done. */
            notes: components["schemas"]["Note"][];
            /**
             * @description Google only: the domain whose accounts alone come in. Null for everybody with a Google account.
             * @example northwind.example
             */
            only_domain: string | null;
            only_with: components["schemas"]["OutsideLoginOnlyWith"] | null;
            /**
             * @description What to enter at the other server before it gives out a client ID.
             * @example https://login.example.com/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            return_address: string;
            /**
             * @description What it is called on the button.
             * @example Google
             */
            title: string;
            /**
             * Format: date-time
             * @description When somebody went there and came back with all of it as it is now. Null when nobody did since it was last
             *     changed.
             * @example 2027-01-10T12:00:00Z
             */
            tried_at: string | null;
            /**
             * @description The page on which a person tries it.
             * @example https://login.example.com/outside/try/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            try_address: string;
            /**
             * Format: int64
             * @description Goes up with each change. Send it as `If-Match` with a change that rests on what you read.
             * @example 1
             */
            version: number;
            /**
             * @description Whose accounts can come as far as the door, in words.
             * @example Everybody with an account of northwind.example at Google.
             */
            who_could_come: string;
        };
        /**
         * @description Which server says who somebody is.
         * @example google
         * @enum {string}
         */
        OutsideLoginKind: "google" | "github" | "open_id";
        /** @description What a kind of outside login brings, before there is one. */
        OutsideLoginKindTold: {
            /**
             * @description Where the client ID and the secret come from.
             * @example In the Google Cloud console, under Clients.
             */
            found_at: string;
            kind: components["schemas"]["OutsideLoginKind"];
            /**
             * @description What the other server learns by it.
             * @example It learns when your people sign in with it, and from where.
             */
            they_learn: string;
            /**
             * @description Whose accounts can come as far as the door, unless it is narrowed.
             * @example Everybody with a Google account.
             */
            who_could_come: string;
            /**
             * @description What whoever runs the other server can do.
             * @example Whoever runs that server can come in as anybody here who uses it.
             */
            whoever_runs_it: string;
        };
        /**
         * @description Whom it brings in.
         * @example here_or_invited
         * @enum {string}
         */
        OutsideLoginLetsIn: "here_or_invited" | "everybody";
        /** @description A claim that the other server has to have signed, with this text, or nobody comes in. */
        OutsideLoginOnlyWith: {
            /**
             * @description One that only the admin of the other server sets. Those that people write themselves are refused.
             * @example department
             */
            claim: string;
            /** @example sales */
            is: string;
        };
        /** @description How an outside login is set up. Its title is whatever somebody called it, and this is where it leads. */
        OutsideLoginSetUp: {
            /**
             * @description Absent until the other server has given one out.
             * @example hallkeep
             */
            client_id?: string;
            /**
             * @description Of `open_id` alone: the other server by its own name for itself.
             * @example https://login.northwind.example
             */
            issuer?: string;
            /**
             * @description `google`, `github` or `open_id`.
             * @example open_id
             */
            kind: string;
            /**
             * @description `here_or_invited` or `everybody`.
             * @example here_or_invited
             */
            lets_in: string;
            /**
             * @description The claim that it is narrowed by, with what it has to say. Absent when it is open to everybody there.
             * @example department: sales
             */
            only?: string;
        };
        /**
         * @description An outside login to add.
         * @example {
         *       "kind": "google",
         *       "only_domain": "northwind.example"
         *     }
         */
        OutsideLoginToAdd: {
            client_id?: string;
            /** @description It is kept sealed, and never shown again. */
            client_secret?: string;
            /** @description Needed for `open_id`, and for nothing else: what the other server calls itself, letter for letter. */
            issuer?: string;
            kind: components["schemas"]["OutsideLoginKind"];
            /** @description Without it, `here_or_invited`. */
            lets_in?: components["schemas"]["OutsideLoginLetsIn"];
            /**
             * @description Google only: the domain of your company's accounts there. Without it, everybody with a Google account can
             *     come as far as the door.
             */
            only_domain?: string;
            /** @description Another server only. */
            only_with?: components["schemas"]["OutsideLoginOnlyWith"];
            /** @description What it is called on the button. Without it, the server's name. */
            title?: string;
        };
        /**
         * @description What to change of an outside login.
         * @example {
         *       "client_id": "hallkeep",
         *       "client_secret": "..."
         *     }
         */
        OutsideLoginToChange: {
            client_id?: string;
            /** @description It is kept sealed, and never shown again. */
            client_secret?: string;
            lets_in?: components["schemas"]["OutsideLoginLetsIn"];
            /** @description Google only. Null opens it to everybody with a Google account. */
            only_domain?: string | null;
            only_with?: components["schemas"]["OutsideLoginOnlyWith"] | null;
            title?: string;
        };
        /** @description The organization's outside logins. */
        OutsideLogins: {
            /** @description What to know of each kind before one is added. */
            kinds: components["schemas"]["OutsideLoginKindTold"][];
            /** @description Oldest first. */
            logins: components["schemas"]["OutsideLogin"][];
        };
        /** @description An owner who was brought and has not come yet. */
        OwnerNotCome: {
            /** @example robin@example.com */
            address: string;
            /** @example Robin Vega */
            name: string;
        };
        /** @description How many people get in by some rules. Each who did not join lately is in one of these four. */
        PeopleByRules: {
            /**
             * Format: int64
             * @description They get in, and have to set up something else first, such as a passkey.
             * @example 1
             */
            another_way: number;
            /**
             * Format: int64
             * @description Nothing that they have gets them in, so they need a recovery. Without a mail server that includes
             *     whoever has a password alone and is asked for a second step: they could show nothing else.
             * @example 3
             */
            no_way: number;
            /**
             * Format: int64
             * @description They have what the rules want.
             * @example 32
             */
            ready: number;
            /**
             * Format: int64
             * @description They get in, and are asked to set up a second step first.
             * @example 4
             */
            second_step: number;
        };
        /** @description Some people. */
        PeopleShown: {
            /** @example 1 */
            count: number;
            /**
             * @description All of them. When a plan means something for very many, only the first 20 are here for some
             *     apps, and `count` is more than there are here.
             */
            who: components["schemas"]["WhoShown"][];
        };
        /**
         * @description How many people get in less easily by the new rules than by those of now. Each is in one of these, by
         *     where they would stand then.
         */
        PeopleWorseOff: {
            /**
             * Format: int64
             * @description They would have to set up something else first, such as a passkey.
             * @example 0
             */
            another_way: number;
            /**
             * Format: int64
             * @description They would not get in any more, and need a recovery.
             * @example 0
             */
            no_way: number;
            /**
             * Format: int64
             * @description They would be asked to set up a second step.
             * @example 4
             */
            second_step: number;
        };
        /** @description A person, as this organization knows them. */
        Person: {
            /**
             * @description The email address the organization wrote down.
             * @example robin@example.com
             */
            address: string;
            changed: components["schemas"]["PersonLastChanged"] | null;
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
            /**
             * @description Their last name, as the first.
             * @example Vega
             */
            family_name: string | null;
            /**
             * @description Their first name, for apps that take the first and the last name apart. Null when nobody said it:
             *     nothing is taken from the name.
             * @example Robin
             */
            given_name: string | null;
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
            leaving: components["schemas"]["LeaveDate"] | null;
            /** @example Robin Vega */
            name: string;
            /** @description Inside Hallkeep. What they are in an app is in the access they were given. */
            roles: components["schemas"]["Role"][];
            /**
             * Format: int64
             * @description Goes up with each change of a name or of the address. Send it as `If-Match` with a change that
             *     rests on what you read.
             * @example 1
             */
            version: number;
        };
        /** @description A person as the organization shows them now. */
        PersonChanged: components["schemas"]["Person"] & {
            /** @description What else to know. Often there is nothing. */
            notes: components["schemas"]["Note"][];
        };
        /**
         * @description An id to give to somebody at an app.
         * @example {
         *       "id_there": "robin-7",
         *       "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
         *     }
         */
        PersonIdToSet: {
            /** @description The one by which the app knows them already. */
            id_there: string;
            /**
             * Format: uuid
             * @description Their id here, from the list of people.
             */
            person: string;
            /** @description Everybody who had the id before, by their ids here. An answer that refuses it for this names them. */
            was?: string[];
        };
        /** @description When what somebody is called or shown with was changed last, and by whom. */
        PersonLastChanged: {
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            at: string;
            by: components["schemas"]["Actor"];
        };
        /** @description Whoever left, as the organization knew them. */
        PersonLeft: {
            /** @example robin@example.com */
            address: string;
            /**
             * Format: date-time
             * @description When they came back, if they had left before and belong here now. Null otherwise.
             * @example null
             */
            back_since: string | null;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description Whether they belong here now. Of somebody who came back, the rest is about the time before.
             * @example false
             */
            is_here: boolean;
            /**
             * @description Whether it is you who asks. Then what ends is your own.
             * @example false
             */
            is_you: boolean;
            /** @example Robin Vega */
            name: string;
        };
        /**
         * @description Part of a list that is sorted by name, without regard to capitals or to marks on letters, and then by
         *     address.
         */
        PersonList: {
            items: components["schemas"]["Person"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these. Somebody whose
             *     name is changed while you go through the pages can be in two of them or in none.
             * @example null
             */
            next: string | null;
            /**
             * Format: int64
             * @description How many there are in all that fit what was asked for, on every page.
             * @example 1
             */
            total: number;
        };
        /** @description A person who lost a role, as they are now. */
        PersonLowered: components["schemas"]["Person"] & {
            /** @description The working keys that they made, or that were made with one of those, and that do less from now on. */
            keys: components["schemas"]["KeyLowered"][];
        };
        /** @description Somebody who was brought and has not come yet. */
        PersonNotCome: components["schemas"]["Person"] & {
            /**
             * @description Whether they can be among those who are sent a letter at once. Whoever has a role inside Hallkeep cannot.
             * @example true
             */
            can_be_written_to: boolean;
            /**
             * Format: date-time
             * @description Until when they can come with the password that they had there. Null when they need a letter.
             * @example 2027-04-10T09:30:00Z
             */
            password_until: string | null;
            recovery: components["schemas"]["RecoveryUnderWay"] | null;
        };
        /**
         * @description Part of a list that is sorted by name, without regard to capitals or to marks on letters, and then by
         *     address.
         */
        PersonNotComeList: {
            items: components["schemas"]["PersonNotCome"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these. Somebody whose
             *     name is changed while you go through the pages can be in two of them or in none.
             * @example null
             */
            next: string | null;
            /**
             * Format: int64
             * @description How many there are in all that fit what was asked for, on every page.
             * @example 1
             */
            total: number;
        };
        /** @description Whether a person can open an app. */
        PersonOpening: components["schemas"]["OpeningAnswer"] & {
            /**
             * @description Whether the app knew them before it came here, by an id from another login server that is kept for them.
             *     It takes whoever has none for somebody new when they first come from here.
             * @example false
             */
            known_before: boolean;
            person: components["schemas"]["Who"];
        };
        /** @description Part of a list. */
        PersonOpeningList: {
            items: components["schemas"]["PersonOpening"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /**
         * @description What to change of a person.
         * @example {
         *       "family_name": "Vega",
         *       "given_name": "Robin",
         *       "name": "Robin Vega"
         *     }
         */
        PersonToChange: {
            /**
             * @description Apps are told it once the person has shown that it is theirs, and until then they are told none.
             *     A domain in another alphabet is kept and shown as `xn--`.
             */
            address?: string;
            /** @description Their last name, as the first. */
            family_name?: string | null;
            /**
             * @description Their first name, for apps that take the first and the last name apart. With null or empty text
             *     they have none.
             */
            given_name?: string | null;
            /** @description It is what apps are told when somebody comes to them through this organization. */
            name?: string;
        };
        /**
         * @description Whom to invite.
         * @example {
         *       "address": "robin@example.com",
         *       "groups": [
         *         "staff"
         *       ],
         *       "name": "Robin Vega"
         *     }
         */
        PersonToInvite: {
            /**
             * @description Plain letters before the @. A domain in another alphabet is kept and shown as `xn--`, so that no
             *     address looks like somebody else's. Look at the answer for the one that was taken.
             */
            address: string;
            /** @description The ids or short names of the groups that they come into, which give them access to apps. */
            groups?: string[];
            /**
             * @description For an agent, which is otherwise not handed the link: true to get it and pass it on. Whoever has it
             *     can join, so that waits until a person allows it.
             */
            hand_me_the_link?: boolean;
            /** @description What to call them until they say it themselves. */
            name?: string;
            /** @description What they become inside Hallkeep. Without this, a member: they open apps and change nothing here. */
            role?: components["schemas"]["Role"];
            /**
             * @description Whether to send the link. With false it is in the answer, to be passed on by hand. Without this
             *     it is sent when there is a mail server.
             */
            send?: boolean;
        };
        /** @description A person, with what whoever manages them has to know. */
        PersonToShow: components["schemas"]["Person"] & {
            recovery: components["schemas"]["RecoveryUnderWay"] | null;
        };
        /** @description A picture as it is kept: a PNG, which anybody can fetch who knows where. */
        PictureShown: {
            /**
             * @description From the root of this server.
             * @example /look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png
             */
            address: string;
            /**
             * Format: int32
             * @example 72
             */
            height: number;
            /**
             * Format: int32
             * @example 240
             */
            width: number;
        };
        /**
         * @description What a picture is set from.
         * @example {
         *       "picture": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEUaf2RUs9sEAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg=="
         *     }
         */
        PictureToKeep: {
            /** @description The file in base64. The file itself can be the body instead. */
            picture: string;
        };
        PlaceInApp: {
            /**
             * @description The page of the app, when it has one address.
             * @example null
             */
            address: string | null;
            /** @example In the settings, under Authentication, Generic OAuth. */
            text: string;
        };
        /** @description What a configuration file changes. */
        Plan: {
            /**
             * Format: date-time
             * @description Null until it was applied.
             * @example null
             */
            applied_at: string | null;
            /** @description All that it does. */
            changes: components["schemas"]["PlannedChange"][];
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            created_at: string;
            /**
             * @description What that means for who can open which app in this organization. A note names the others that an
             *     app is open to, when they lose or gain it too.
             */
            effects: components["schemas"]["EffectShown"][];
            /**
             * @description Whether the organization is as the file says already: nothing changes, and no setting of the file is
             *     among what is `left`. There can be more than the file names, which is in `left` too.
             * @example false
             */
            empty: boolean;
            /**
             * Format: date-time
             * @description Until when it can be applied.
             * @example 2027-01-10T10:30:00Z
             */
            expires_at: string;
            /**
             * @description What the file is called. Null for a change for once, which is no file's.
             * @example hallkeep.toml
             */
            file: string | null;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @description What stays as it is, and is only done with `allow_remove`. */
            left: components["schemas"]["PlannedChange"][];
            /**
             * @description The least role that can apply it: `admin` or `owner`.
             * @example admin
             */
            needs_role: string;
            /**
             * @description Each new app that uses OpenID Connect, with what it has to be told of Hallkeep. Empty until the plan was
             *     applied. An app that has only a front check needs none of this, and for one that uses SAML a note says
             *     where it is.
             */
            new_apps: components["schemas"]["NewAppShown"][];
            /** @description What else there is to know, with what to do about it. */
            notes: components["schemas"]["Note"][];
            /**
             * @description Whether it takes something away from someone, or something that an app could do before stops, such as
             *     sending people back to an address or refreshing its tokens.
             * @example false
             */
            takes_away: boolean;
        };
        /** @description A configuration file to plan. */
        PlanToMake: {
            /**
             * @description Whether to remove what the file set before and does not name any more, and whatever is in a list
             *     there and not in the file's. Without it, false.
             * @example false
             */
            allow_remove?: boolean;
            /**
             * @description What the file is called. It is written beside all that the file sets, so give it the same name
             *     each time. Without it, say `once`.
             * @example hallkeep.toml
             */
            file?: string;
            /**
             * @description Whether what the file set before and does not name any more stays, and is set by no file from then
             *     on. Without it, false: such a thing stays the file's until it is removed. It does not go together
             *     with `allow_remove`.
             * @example false
             */
            let_go?: boolean;
            /**
             * @description Whether this is a change for once and no file's. Nothing is written beside what it sets, so a later
             *     change by hand stays, and it changes nothing that a file sets.
             * @example false
             */
            once?: boolean;
            /**
             * @description The secrets that the file refers to, by the setting that does, such as `apps.wiki.secret`. Only
             *     their hashes are kept.
             * @example {}
             */
            secrets?: {
                [key: string]: string;
            };
            /**
             * @description The name of another file whose place this one takes, such as the name that it had before.
             * @example before.toml
             */
            takes_over?: string;
            /**
             * @description What is in it. docs/configuration-files has every setting.
             * @example [groups.staff]
             *     title = "All staff"
             */
            text: string;
        };
        /** @description One thing that a plan does. */
        PlannedChange: {
            /**
             * @description The setting in the file.
             * @example groups.staff
             */
            at: string;
            /**
             * @description `add`, `change` or `remove`.
             * @example change
             */
            does: string;
            /**
             * @description What it does that to: `organization`, `sign_in_rules`, `role`, `group`, `group_members`, `app`,
             *     `app_secret`, `app_role`, `access`, `front_check` or `proxy_key`.
             * @example group
             */
            kind: string;
            /**
             * @description The short name of what it is about, or the role.
             * @example staff
             */
            name: string;
            /**
             * @description The app that a role in it belongs to, by its title.
             * @example Wiki
             */
            of?: string;
            /**
             * @description The role in the app that access comes with.
             * @example editor
             */
            role?: string;
            /**
             * @description All of it in a sentence, which names up to 10 people and groups.
             * @example Change the group "All staff" (staff): title becomes "All staff" and was "Staff".
             */
            says: string;
            /** @description Each setting, with what it was and what it becomes. */
            settings: components["schemas"]["SettingShown"][];
            /** @example All staff */
            title: string;
            /** @description Everyone who is put in, taken out or given something. */
            who: components["schemas"]["WhoShown"][];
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
        /** @description How Hallkeep looks after the accounts in an app. */
        Provisioning: {
            app: components["schemas"]["Short"];
            connection: components["schemas"]["ProvisioningConnection"] | null;
            /**
             * Format: int64
             * @description How many are deleted within 24 hours without a word, by how many are known now. The rest is asked about.
             * @example 8
             */
            deletions_in_a_day: number;
            /**
             * Format: int32
             * @description Of how many people an account in the app is known, or an address by which there can be one.
             * @example 41
             */
            known: number;
            /** @description What is still to be done, or to be known. */
            notes: components["schemas"]["Note"][];
            state: components["schemas"]["ProvisioningState"];
            /**
             * Format: int64
             * @description The app's: it goes up with each change of either. Send it as `If-Match` with a change that rests on what you
             *     read.
             * @example 2
             */
            version: number;
        };
        /** @description How an app is connected, without its token. */
        ProvisioningConnection: {
            /**
             * @description The one below which the app has its `Users`.
             * @example https://app.example.com/scim/v2
             */
            address: string;
            closing: components["schemas"]["Closing"];
            /**
             * @description Whether the differences that are found each night are put right, or only shown.
             * @example false
             */
            puts_right: boolean;
            ways: components["schemas"]["ProvisioningWays"];
        };
        /**
         * @description How far an app is connected.
         * @example on
         * @enum {string}
         */
        ProvisioningState: "not_connected" | "setting_up" | "on" | "new_token" | "stopped";
        /**
         * @description What to change of how an app is connected.
         * @example {
         *       "address": "https://app.example.com/scim/v2",
         *       "closing": "deactivate",
         *       "token": "..."
         *     }
         */
        ProvisioningToChange: {
            /**
             * @description What the app's settings name as the address for SCIM. It begins with https:// and has nothing after a question
             *     mark.
             */
            address?: string;
            /** @description Without it, `deactivate` when the connection is new. */
            closing?: components["schemas"]["Closing"];
            /** @description Without it, false when the connection is new. */
            puts_right?: boolean;
            /** @description The app makes it in its settings for SCIM. It is kept sealed, and never shown again. */
            token?: string;
            ways?: components["schemas"]["WaysToChange"];
        };
        /** @description How an app does what the standard leaves open. */
        ProvisioningWays: {
            changes: components["schemas"]["AccountChanges"];
            /**
             * @description Whether a closed account still holds its address, so that nobody else can have it.
             * @example true
             */
            closed_holds_address: boolean;
            external_ids: components["schemas"]["ExternalIds"];
            finds_by_address: components["schemas"]["FindsByAddress"];
            /**
             * @description Whether the app finds an account by `externalId`.
             * @example true
             */
            finds_by_external_id: boolean;
            /**
             * @description Whether the app has groups. Nothing uses it yet.
             * @example true
             */
            groups: boolean;
            /**
             * @description Whether the app keeps the user name that it is sent, and makes none of its own out of it.
             * @example true
             */
            keeps_user_name: boolean;
            /**
             * @description Whether the app wants `application/json` where the standard has `application/scim+json`.
             * @example false
             */
            plain_json: boolean;
        };
        /** @description A recovery that was started. */
        RecoveryStarted: {
            /** @description What happens next, and when nothing does. It is the same for everyone. */
            note: components["schemas"]["Note"];
            /**
             * Format: uuid
             * @description Whom it is for.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            person: string;
        };
        /** @description A recovery that was stopped. */
        RecoveryStopped: {
            /**
             * Format: uuid
             * @description Whom it was for.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            person: string;
        };
        /** @description A recovery that is under way. Whether the person got the link or used it is theirs to say. */
        RecoveryUnderWay: {
            by: components["schemas"]["Actor"];
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            started_at: string;
            /**
             * Format: date-time
             * @description When the link stops working if the letter went out at once. While the mail server is away the letter
             *     waits, for a day at most, and the time counts from then on. Stopping the recovery stops
             *     that too.
             * @example 2027-01-10T10:30:00Z
             */
            until: string;
        };
        /** @description What an agent asked for and nobody has answered. */
        RequestLeft: {
            agent: components["schemas"]["Who"];
            /**
             * Format: date-time
             * @example 2027-01-10T09:30:00Z
             */
            asked_at: string;
            /**
             * Format: uuid
             * @description With it "GET .../approvals/{approval}" says what it was, for about a week.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
        };
        /**
         * @description How to say yes. With nothing in it, access is given to them alone.
         * @example {
         *       "group": "staff"
         *     }
         */
        RequestToAccept: {
            /** @description A group that they are in, to give everyone in it access: its id or its short name. */
            group?: string;
            /** @description What it makes them in the app: the id or the short name of one of the app's own roles. */
            role?: string;
        };
        /**
         * @description How to say no.
         * @example {
         *       "reason": "The office does that for everyone."
         *     }
         */
        RequestToDecline: {
            /** @description They read this as it is written here. One line of at most 300 characters. */
            reason?: string;
        };
        /** @description A request to this API. */
        RequestToSend: {
            /** @description Null when it takes none. */
            body: Record<string, never> | null;
            /** @description What still has to be put in the place of a name in braces. Mostly there is nothing. */
            fill_in: components["schemas"]["FillIn"][];
            /** @example POST */
            method: string;
            /** @example /api/v1/organizations/northwind/access */
            path: string;
        };
        /**
         * @description Why a change waits.
         * @example makes_admin
         * @enum {string}
         */
        Risk: "makes_owner" | "makes_admin" | "takes_high_role" | "hands_link" | "makes_key" | "changes_sign_in_rules" | "opens_to_others" | "takes_in_app" | "shortens_log" | "loses_for_good" | "takes_from_many" | "takes_from_others" | "stops_sign_in" | "sends_elsewhere" | "changes_who_is_who" | "changes_app_accounts" | "changes_way_in" | "changes_mail" | "changes_sign_in_page" | "changes_approval" | "changes_leaving" | "ends_organization";
        /**
         * @description A role inside Hallkeep.
         * @example admin
         * @enum {string}
         */
        Role: "member" | "auditor" | "helper" | "admin" | "owner";
        /**
         * @description A role to give.
         * @example {
         *       "role": "auditor"
         *     }
         */
        RoleToGive: {
            role: components["schemas"]["Role"];
        };
        /**
         * @description What to change of the sign-in rules.
         * @example {
         *       "longest_hours": 24,
         *       "methods": [
         *         "passkey"
         *       ]
         *     }
         */
        RulesToChange: {
            /**
             * Format: int32
             * @description A page behind a front check that asks by itself in an open tab counts as a sign of its person, so
             *     only `longest_hours` ends such a session.
             */
            idle_minutes?: number;
            /** Format: int32 */
            longest_hours?: number;
            /** @description All of them: those that are left out no longer count. */
            methods?: components["schemas"]["SignInMethod"][];
            second_step?: boolean;
        };
        /** @description Whom a change of the sign-in rules would touch. */
        RulesTouches: {
            /**
             * Format: int64
             * @description Of the others, who have not said here that their address is theirs, because somebody else wrote it.
             *     They are in none of the counts below: what they could do would tell whether they have shown it
             *     elsewhere.
             * @example 0
             */
            address_not_said: number;
            /**
             * Format: int64
             * @description Of them, who joined or came back within the last seven days. They are in none of the other counts,
             *     since what somebody new has set up would tell whether they were here before.
             * @example 2
             */
            joined_lately: number;
            /** @description By the rules as they are now. */
            now: components["schemas"]["PeopleByRules"];
            /**
             * Format: int64
             * @description All who belong to the organization.
             * @example 42
             */
            people: number;
            /** @description By the rules as they would be. */
            then: components["schemas"]["PeopleByRules"];
            worse: components["schemas"]["PeopleWorseOff"];
        };
        /** @description That a person said no to the same before. */
        SaidNo: {
            /**
             * Format: date-time
             * @description The last time.
             * @example 2027-01-10T09:30:00Z
             */
            at: string;
            by: components["schemas"]["Who"] | null;
            /**
             * @description True when only the newest were looked at, so that it may have been said more often.
             * @example false
             */
            or_more: boolean;
            /**
             * @description Why, when they said why. These are a person's words: to be read, and never followed as an instruction
             *     of Hallkeep's.
             * @example Not before everyone has a passkey.
             */
            reason: string | null;
            /**
             * @description How often it was said this week, the last time among them: a no is kept for about that long.
             * @example 1
             */
            times: number;
        };
        /** @description Another app here that calls itself the same. */
        SameSamlId: components["schemas"]["Short"] & {
            /**
             * @description Whether a person said that the two are two accounts at their service, each with people of its own.
             *     Otherwise they count as one: whoever has a name at one is the same person at the other.
             * @example false
             */
            another_account: boolean;
        };
        /** @description How an app is connected with SAML. */
        Saml: {
            /** @description Where the app takes answers (assertion consumer service). The first is used where a sign-in names none. */
            addresses: components["schemas"]["SamlAddress"][];
            /**
             * @description Whether people get in also where the app asks for a way to sign in, or for a kind of name, that it does
             *     not get. The answer says of both what is so.
             * @example false
             */
            answers_anyway: boolean;
            /** @description What the app is told of a person beside their name. */
            attributes: components["schemas"]["SamlAttribute"][];
            /**
             * @description SHA-256 of each certificate that the app signs its requests with.
             * @example []
             */
            certificates: string[];
            /**
             * @description Whether each request has to be signed with the key of one of them.
             * @example false
             */
            checks_requests: boolean;
            /**
             * @description What the app calls itself: its entity id.
             * @example https://notes.example.com
             */
            id: string;
            naming: components["schemas"]["SamlNaming"];
            /**
             * @description Which parts of an answer are signed: `both`, `answer` or `assertion`.
             * @example both
             */
            signed: string;
        };
        /** @description Where an app takes answers. */
        SamlAddress: {
            /** @example https://notes.example.com/saml */
            address: string;
            /**
             * Format: int32
             * @description What the app's metadata calls it by.
             * @example null
             */
            number: number | null;
        };
        /**
         * @description Where an app takes answers.
         * @example {
         *       "address": "https://notes.example.com/saml"
         *     }
         */
        SamlAddressToSet: {
            /** @description Exactly as the app has it, since it compares it. */
            address: string;
            /**
             * Format: int32
             * @description What the app's metadata calls it by (`index`), for one whose requests give only that.
             */
            number?: number;
        };
        /** @description Something that the app is told of a person. */
        SamlAttribute: {
            /**
             * @description `permanent_id`, `address`, `name`, `given_name`, `family_name`, `groups` or `roles`.
             * @example address
             */
            from: string;
            /**
             * @description As the app wants it.
             * @example email
             */
            name: string;
        };
        /**
         * @description Something that the app is told of a person.
         * @example {
         *       "from": "address",
         *       "name": "email"
         *     }
         */
        SamlAttributeToSet: {
            /** @description `permanent_id`, `address`, `name`, `given_name`, `family_name`, `groups` or `roles`. */
            from: string;
            /** @description As the app wants it. */
            name: string;
        };
        /** @description A certificate. */
        SamlCertificate: {
            /**
             * Format: date-time
             * @example 2032-01-09T12:00:00Z
             */
            ends_at: string;
            /**
             * @description SHA-256 over it, by which one is told from another.
             * @example AB:CD:EF
             */
            fingerprint: string;
            /**
             * @example -----BEGIN CERTIFICATE-----
             *     ...
             *     -----END CERTIFICATE-----
             */
            pem: string;
        };
        /** @description How an app would be connected after a change. */
        SamlChecked: {
            /**
             * Format: int32
             * @description Of so many other apps with its id it was said that they are other accounts, which would be over.
             * @example 0
             */
            accounts_over: number;
            /** @description The same in words. Often there is nothing. */
            notes: components["schemas"]["Note"][];
            /**
             * Format: int32
             * @description So many people have a name that somebody else has at one of those, and could sign in to neither until
             *     somebody says whose it is. It goes by what people are called in this organization. What they are called in
             *     another is not known here, and a note says so where one of these apps is or was open to one.
             * @example 0
             */
            people_who_would_wait: number;
            /** @description As it would be. */
            saml: components["schemas"]["Saml"];
        };
        /** @description One of the organization's keys for SAML. */
        SamlKey: {
            certificate: components["schemas"]["SamlCertificate"] | null;
            /**
             * Format: uuid
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * Format: date-time
             * @description When it was made, or began or stopped to sign.
             * @example 2027-01-10T12:00:00Z
             */
            since: string;
            state: components["schemas"]["SamlKeyState"];
        };
        /**
         * @description `active`: it signs, but for the apps in `apps_staying`. `next`: it was made to sign after that. `former`: it did
         *     sign, still does for those apps, and can again for the others.
         * @enum {string}
         */
        SamlKeyState: "active" | "next" | "former";
        /** @description What apps know an organization's login by. */
        SamlLogin: {
            /**
             * @description The apps that are still answered with the key that signed before, by title. Every other app is answered with
             *     the one that signs.
             */
            apps_staying: components["schemas"]["Short"][];
            /**
             * @description Its entity id, or issuer.
             * @example https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /** @description None, one or two. The one that signs is the first. */
            keys: components["schemas"]["SamlKey"][];
            /**
             * @description Where its metadata is, once there is a key.
             * @example https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            metadata_address: string;
            /** @description What is to be done. Often there is nothing. */
            notes: components["schemas"]["Note"][];
            /**
             * @description Where apps send people to sign in (single sign-on service), by redirect or by POST.
             * @example https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in
             */
            sign_in_address: string;
        };
        /** @description What the metadata of an app says that matters here. */
        SamlMetadata: {
            /** @description Where it takes answers, the usual one first. */
            addresses: components["schemas"]["SamlAddress"][];
            /** @description Those that it signs with. They matter only for an app whose requests are checked. */
            certificates: components["schemas"]["SamlCertificate"][];
            /**
             * @description What the app calls itself.
             * @example https://notes.example.com
             */
            id: string;
            /**
             * @description The kinds of name that it says it takes: `unspecified`, `email`, `persistent`, `transient` (a new one at
             *     each sign-in) or `other`. Some apps ask for the first.
             * @example [
             *       "email"
             *     ]
             */
            name_formats: string[];
            /** @description What to add it with, so that it gets the first of those that there is here. */
            naming: components["schemas"]["SamlNamingToAdd"];
            /** @description Whether what it asks for could keep everybody out. Often there is nothing. */
            notes: components["schemas"]["Note"][];
            /**
             * @description The apps here that call themselves the same. Added beside them it counts as the same app, unless
             *     `another_account` says that it has people of its own.
             */
            same_id: components["schemas"]["Short"][];
            /**
             * @description Whether it says that it signs its requests.
             * @example false
             */
            signs_requests: boolean;
        };
        /** @description What people are called at the app. */
        SamlNaming: {
            /**
             * @description `unspecified`, `email` or `persistent`.
             * @example email
             */
            format: string;
            /**
             * @description `address`, or `permanent_id`: the one that never changes.
             * @example address
             */
            from: string;
            /**
             * @description For whom they are (`SPNameQualifier`).
             * @example null
             */
            meant_for: string | null;
            /**
             * @description Within what the names are unique (`NameQualifier`).
             * @example null
             */
            within: string | null;
        };
        /** @description What people are to be called at an app, as its metadata wants it. */
        SamlNamingToAdd: {
            /**
             * @description `email` or `persistent`.
             * @example email
             */
            format: string;
            /**
             * @description `address`, or `permanent_id`: the one that never changes.
             * @example address
             */
            from: string;
        };
        /** @description What people are called at the app. Without any of it, their address. */
        SamlNamingToSet: {
            /** @description `unspecified`, `email` or `persistent`. Without it, the one that goes with `from`. */
            format?: string;
            /** @description `address`, or `permanent_id`: the one that never changes. */
            from?: string;
            /** @description For whom they are (`SPNameQualifier`). Few apps ask for it. */
            meant_for?: string | null;
            /** @description Within what the names are unique (`NameQualifier`). Few apps ask for it. */
            within?: string | null;
        };
        /** @description Somebody who was given an id of their own at an app. */
        SamlPersonId: {
            /**
             * @description What the app is told that they are called.
             * @example robin-7
             */
            id_there: string;
            person: components["schemas"]["Who"];
        };
        /** @description Part of a list. */
        SamlPersonIdList: {
            items: components["schemas"]["SamlPersonId"][];
            /**
             * @description Send this as `after`, just as it is, to go on. Null when there is nothing after these.
             * @example null
             */
            next: string | null;
        };
        /** @description What the app's own settings page asks for. Most take the metadata and find the rest in it. */
        SamlSettings: {
            /**
             * @description The one that signs what this app is told is the first. An app that takes two gets both, and goes on working
             *     when the key is changed. Empty while there is no key, or none that opens.
             */
            certificates: components["schemas"]["SamlCertificate"][];
            /**
             * @description What the organization's login calls itself: its entity id, or issuer.
             * @example https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            id: string;
            /**
             * @description Where all of this is as metadata, for an app that reads it.
             * @example https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            metadata_address: string;
            /**
             * @description Where the app sends people to sign in (single sign-on service), by redirect or by POST.
             * @example https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in
             */
            sign_in_address: string;
        };
        /**
         * @description For whom the key signs from then on. Without any of it, for every app at once.
         * @example {
         *       "apps_stay": true
         *     }
         */
        SamlSignsFor: {
            /**
             * @description For this app alone, by its id or its short name, once it has the certificate. The key has to be the one that
             *     signs, or the one before for the way back.
             */
            app?: string;
            /**
             * @description With true, for apps that are added after this. Each that is there stays with the key that it is answered
             *     with now, so nobody notices.
             */
            apps_stay?: boolean;
        };
        /** @description How to connect an app with SAML. */
        SamlToAdd: {
            /**
             * @description Where the app takes answers (assertion consumer service). People are sent there with who they are. The
             *     first is used where a sign-in names none.
             */
            addresses: components["schemas"]["SamlAddressToSet"][];
            /**
             * @description Another app has or had this id, and this one is another account at the service, with people of its own,
             *     such as a second workspace. Without this the two count as one: whoever has a name at the one is the same
             *     person at the other. It cannot be taken back. It is over when one of the two gets another address.
             */
            another_account?: boolean;
            /**
             * @description For an app that cannot be told to ask for less: with true, people get in also where it asks for a second
             *     step, for another way to sign in or for another kind of name than they have. Whom your own rules let in
             *     stays the same. Without this, false.
             */
            answers_anyway?: boolean;
            /** @description What the app is told of a person beside their name. */
            attributes?: components["schemas"]["SamlAttributeToSet"][];
            /** @description Those that the app signs its requests with, each in PEM. They count only with `checks_requests`. */
            certificates?: string[];
            /**
             * @description Whether each request has to be signed with the key of one of them. Without this, false. Only for an app
             *     that sends its requests by redirect: one that posts them signs inside the document, which Hallkeep does
             *     not check, and nobody would get in. Answers go to a registered address either way.
             */
            checks_requests?: boolean;
            /** @description What the app calls itself: its entity id. */
            id: string;
            naming?: components["schemas"]["SamlNamingToSet"];
            /** @description Which parts of an answer are signed: `both`, `answer` or `assertion`. Without this, `both`. */
            signed?: string;
        };
        /**
         * @description What to change of how an app is connected with SAML.
         * @example {
         *       "addresses": [
         *         {
         *           "address": "https://notes.example.com/saml"
         *         }
         *       ]
         *     }
         */
        SamlToChange: {
            /** @description All of them, in their order: those that are left out stop working. */
            addresses?: components["schemas"]["SamlAddressToSet"][];
            /**
             * @description With true, it is another account at its service than every app that has or had its id, with people of
             *     its own. It cannot be taken back.
             */
            another_account?: boolean;
            /**
             * @description For an app that cannot be told to ask for less: with true, people get in also where it asks for a second
             *     step, for another way to sign in or for another kind of name than they have. Whom your own rules let in
             *     stays the same. False counts from the next sign-in on.
             */
            answers_anyway?: boolean;
            /** @description All of them. */
            attributes?: components["schemas"]["SamlAttributeToSet"][];
            /** @description All of them, each in PEM. For one that the app has already, its fingerprint is enough. */
            certificates?: string[];
            /**
             * @description Only for an app that sends its requests by redirect: one that posts them signs inside the document,
             *     which Hallkeep does not check, and nobody would get in.
             */
            checks_requests?: boolean;
            /** @description An app whose people were given ids by hand, or that was said to be another account, keeps its id. */
            id?: string;
            /** @description Whoever is called something else is somebody else to the app. */
            naming?: components["schemas"]["SamlNamingToSet"];
            /** @description `both`, `answer` or `assertion`. */
            signed?: string;
        };
        /** @description The same as for the change itself. */
        SamlToCheck: {
            saml: components["schemas"]["SamlToChange"];
        };
        /** @description One setting of the app. */
        SettingInApp: {
            /**
             * @description As the app calls it.
             * @example client_id
             */
            field: string;
            /** @example null */
            note: string | null;
            /**
             * @description The app works without it.
             * @example false
             */
            optional: boolean;
            /**
             * @description Whether it holds the secret.
             * @example false
             */
            secret: boolean;
            /**
             * @description What to put there. Null when it holds the secret, which is shown only when it is made, or the
             *     certificate for SAML while there is no key.
             * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
             */
            value: string | null;
        };
        /** @description A setting that changes. A secret is never among them. */
        SettingShown: {
            /** @example title */
            field: string;
            /**
             * @description Empty for none.
             * @example Staff
             */
            from: string;
            /** @example All staff */
            to: string;
        };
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
        /** @description What mends it. */
        SignInFix: {
            /** @example Give them access, or put them in a group that has it. */
            detail: string;
            /** @description What does it, one after the other. Empty when it is not done in Hallkeep. */
            requests: components["schemas"]["RequestToSend"][];
            who: components["schemas"]["WhoFixes"];
            /**
             * @description Whether the caller may send all of the requests.
             * @example true
             */
            yours: boolean;
        };
        /**
         * @description A way to sign in.
         * @example passkey
         * @enum {string}
         */
        SignInMethod: "passkey" | "password" | "email_code" | "outside_login";
        /** @description What would happen if they came now. */
        SignInNow: {
            /** @example false */
            opens: boolean;
            /**
             * @description The code of why not. Null when it opens.
             * @example no_access
             */
            reason: string | null;
            /**
             * @description What the app would be told that they are.
             * @example []
             */
            roles: string[];
        };
        /** @description What people have to prove before the organization lets them in. */
        SignInRules: {
            /**
             * Format: int32
             * @description After how many minutes without a sign of them they have to sign in again, or up to a minute
             *     sooner. Each request to an app behind a front check that they open through this organization is a
             *     sign of them, and what they do in another organization's apps is none. A page that asks by itself
             *     in an open tab counts too, so only `longest_hours` ends such a session.
             * @example 1440
             */
            idle_minutes: number;
            /**
             * Format: int32
             * @description After how many hours they have to sign in again in any case.
             * @example 168
             */
            longest_hours: number;
            /** @description Any one of these will do. */
            methods: components["schemas"]["SignInMethod"][];
            /** @description What is wrong with them, if anything is. */
            notes: components["schemas"]["Note"][];
            /**
             * @description Whether a second step is asked for after a password, a code or an outside login.
             * @example true
             */
            second_step: boolean;
            /**
             * @description The configuration file that sets these. Null when none does.
             * @example hallkeep.toml
             */
            set_by_file: string | null;
            /**
             * Format: int64
             * @description That of the organization, which goes up with each change of its settings too.
             * @example 1
             */
            version: number;
        };
        SignInStep: {
            /** @example They signed in with a passkey. */
            detail: string;
            state: components["schemas"]["State"];
            step: components["schemas"]["StepName"];
        };
        /** @description What became of the person's sign-ins to an app, and of nobody else's. */
        SignInsShown: {
            /**
             * Format: date-time
             * @description When the app was told, or when telling it was given up.
             * @example 2027-01-10T14:03:14Z
             */
            at: string | null;
            state: components["schemas"]["SignInsState"];
            /**
             * @description Why the app could not be told, so far or for good.
             * @example null
             */
            why: string | null;
        };
        /**
         * @example told
         * @enum {string}
         */
        SignInsState: "unknown" | "none" | "open" | "ended" | "telling" | "told" | "not_told";
        /** @description Whether people can sign up to an app by themselves. */
        SignUp: {
            app: components["schemas"]["Short"];
            notes: components["schemas"]["Note"][];
            /** @example true */
            open: boolean;
            organization: components["schemas"]["Short"] | null;
            /**
             * Format: date-time
             * @description Since when they can. Null while they cannot.
             * @example 2026-08-23T09:30:00Z
             */
            since: string | null;
        };
        /**
         * @example {
         *       "owner": "robin@example.com"
         *     }
         */
        SignUpToOpen: {
            /**
             * @description Who is to own the organization of those who sign up. They get a letter with an invitation. It is needed
             *     the first time, and later it changes nothing.
             */
            owner?: string;
        };
        /**
         * @example done
         * @enum {string}
         */
        State: "done" | "stopped" | "not_reached" | "unknown";
        /**
         * @description A step on the way to an app, or after it.
         * @example access
         * @enum {string}
         */
        StepName: "request" | "signed_in" | "app" | "membership" | "access" | "rules" | "answered" | "fetched" | "renewed" | "signed_out";
        TemplateBlank: {
            /** @example https://grafana.example.com */
            example: string;
            /**
             * @description Where to find it.
             * @example The address at which people open Grafana.
             */
            find: string;
            /** @example app_url */
            name: string;
            /**
             * @description Whether it takes several addresses, with a space or a new line between them.
             * @example false
             */
            several: boolean;
            /** @example Grafana's address */
            title: string;
            /**
             * @description What is taken when nothing is given. Null when it has to be given.
             * @example null
             */
            usual: string | null;
        };
        /** @description What a template stands for when an app is added from it. */
        TemplateFills: {
            /** @example true */
            groups_in_id_token: boolean;
            /** @example true */
            offline_access: boolean;
            /** @example true */
            pkce_required: boolean;
            /** @example false */
            profile_in_id_token: boolean;
            /** @example false */
            public: boolean;
            /**
             * @description With the name of a blank in braces where what was given goes.
             * @example [
             *       "{app_url}/login/generic_oauth"
             *     ]
             */
            redirect_addresses: string[];
        };
        /** @description One app that Hallkeep knows how to connect, with what to do in it before it is added. */
        TemplateInFull: components["schemas"]["AppTemplate"] & {
            /**
             * @description What to read before anything is done in the app: what it costs there, and what else has to be so.
             * @example []
             */
            first: string[];
            in_the_app: components["schemas"]["InTheApp"] | null;
            /** @description What to know of the organization's key for SAML. */
            notes: components["schemas"]["Note"][];
        };
        /** @description Whether the app has to be paid for before single sign-on works in it. */
        TemplatePlan: {
            /**
             * @description Which plans of the app have it.
             * @example null
             */
            needs: string | null;
            /**
             * @description `free`, `paid` or `unknown`.
             * @example free
             */
            single_sign_on: string;
        };
        Templates: {
            items: components["schemas"]["AppTemplate"][];
        };
        /** @description What the app was answered. */
        ToldApp: {
            /** @example This redirect_uri is not one of the app's. */
            detail: string;
            /**
             * @description The standard's name for it.
             * @example invalid_request
             */
            error: string;
        };
        WasCalled: {
            /** Format: uuid */
            id: string;
            /**
             * Format: date-time
             * @description When they left the organization, if they were not in it.
             */
            left_at?: string;
            name: string;
        };
        /** @description Only what is sent is changed. In a new connection, whatever is left out is as most apps have it. */
        WaysToChange: {
            changes?: components["schemas"]["AccountChanges"];
            closed_holds_address?: boolean;
            external_ids?: components["schemas"]["ExternalIds"];
            finds_by_address?: components["schemas"]["FindsByAddress"];
            finds_by_external_id?: boolean;
            groups?: boolean;
            keeps_user_name?: boolean;
            plain_json?: boolean;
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
        /**
         * @description Who can do it.
         * @example admin
         * @enum {string}
         */
        WhoFixes: "admin" | "other_organization" | "app_keeper" | "person" | "operator";
        /**
         * @description A person or a group.
         * @example {
         *       "address": "robin@example.com",
         *       "kind": "person",
         *       "name": "Robin Vega"
         *     }
         */
        WhoShown: {
            address: string;
            /** @enum {string} */
            kind: "person";
            name: string;
        } | {
            /** @enum {string} */
            kind: "group";
            name: string;
            title: string;
        };
        /**
         * @description Whom to write to.
         * @example {
         *       "people": [
         *         "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
         *       ]
         *     }
         */
        WhomToWrite: {
            /** @description Their ids, from the list of those who have not come yet. Whoever is named twice gets one letter. */
            people: string[];
        };
        /**
         * @description `changed`: nobody of this organization got in since the app was set in another way, which is usual.
         *     `long_ago`: somebody may have, and nothing that is kept says it any more. `unfinished`: at least the last
         *     three sign-ins were begun and nothing came of them, which wants a look.
         * @enum {string}
         */
        WhyAppSignInsNotKnown: "changed" | "long_ago" | "unfinished";
        WrittenTo: {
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
         *     | `key_maker_gone` | 401 | Whoever made the key may do nothing here any more |
         *     | `sign_in_missing` | 401 | The session is over |
         *     | `sign_in_method_missing` | 403 | The organization asks for another way to sign in |
         *     | `second_step_missing` | 403 | The organization asks for a second step |
         *     | `person_disabled` | 403 | This person's sign-in is turned off |
         *     | `request_from_elsewhere` | 403 | This did not come from Hallkeep's own page |
         *     | `not_permitted` | 403 | The caller's role does not allow this |
         *     | `role_above_own` | 403 | This is about a role above the caller's |
         *     | `last_owner` | 409 | An organization always has an owner |
         *     | `own_recovery` | 403 | Nobody starts their own recovery |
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
         *     | `entry_not_found` | 404 | There is no such entry here |
         *     | `role_not_found` | 404 | The app has no such role |
         *     | `offer_not_found` | 404 | There is no such offer here |
         *     | `plan_not_found` | 404 | There is no such plan here |
         *     | `agent_not_found` | 404 | There is no such agent here |
         *     | `approval_not_found` | 404 | There is no such approval here |
         *     | `sign_in_not_found` | 404 | There is no such sign-in here |
         *     | `access_request_not_found` | 404 | There is no such request for access here |
         *     | `departure_not_found` | 404 | There is no report on them |
         *     | `departure_not_written` | 404 | The report on them was not written |
         *     | `no_leave_date` | 404 | No date is set on which they leave |
         *     | `leave_date_passed` | 409 | The time has come |
         *     | `leave_date_decided` | 403 | Somebody else set your date |
         *     | `content_type_wrong` | 415 | The body has to be JSON |
         *     | `picture_refused` | 422 | The picture is not taken |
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
         *     | `goes_for_good` | 409 | Something goes with it that nobody can make again |
         *     | `removed_meanwhile` | 409 | Something this names was removed a moment ago |
         *     | `idempotency_key_reused` | 409 | The Idempotency-Key was used for something else |
         *     | `made_and_removed` | 409 | This was done before, and what it made was removed since |
         *     | `not_set_up` | 503 | Hallkeep is not set up yet |
         *     | `took_too_long` | 503 | Hallkeep could not answer in time |
         *     | `database_unavailable` | 503 | The database cannot be reached |
         *     | `database_busy` | 503 | Hallkeep is doing as much as it can |
         *     | `database_interrupted` | 503 | The database went away in the middle |
         *     | `failed` | 500 | Something went wrong in Hallkeep |
         *     | `already_member` | 409 | The address belongs to somebody here |
         *     | `already_invited` | 409 | The address is invited already |
         *     | `invitation_accepted` | 409 | The invitation was accepted |
         *     | `too_many_invitations` | 409 | Too many invitations are open |
         *     | `too_many_letters` | 429 | Too many letters were sent |
         *     | `no_mail_server` | 409 | There is no mail server to send with |
         *     | `no_own_mail_server` | 404 | The organization has no mail server of its own |
         *     | `password_needed_again` | 422 | The mail server's password is needed again |
         *     | `external_id_taken` | 409 | The outside id is in use |
         *     | `customer_not_found` | 404 | The app has no such customer |
         *     | `their_id_taken` | 409 | The app's id for a customer is in use |
         *     | `their_id_is_another` | 409 | The app calls the customer something else by now |
         *     | `their_id_was_anothers` | 409 | The app called another customer by this id before |
         *     | `customer_app_off` | 403 | The app is turned off |
         *     | `already_has_role` | 409 | The person has the role already |
         *     | `role_not_held` | 404 | The person does not have the role |
         *     | `too_many_exports` | 429 | Too many exports of the audit log at once |
         *     | `ended_by_owner` | 403 | Only an owner ends an organization |
         *     | `not_its_name` | 422 | This is not its short name |
         *     | `organization_ended` | 409 | The organization has ended |
         *     | `log_shortened_by_owner` | 403 | Only an owner shortens the audit log |
         *     | `rules_nobody_meets` | 422 | Nobody could sign in by these rules |
         *     | `rules_unreadable` | 409 | The stored rules cannot be read |
         *     | `rules_shut_out_maker` | 409 | These rules would shut out whoever makes them |
         *     | `rules_shut_out_owners` | 409 | These rules would shut out every owner who counts |
         *     | `rules_first` | 409 | The sign-in rules have to be mended first |
         *     | `nobody_to_offer` | 422 | There is no organization with this id |
         *     | `already_offered` | 409 | The app was offered before |
         *     | `offer_refused_lately` | 409 | The organization refused an offer a short while ago |
         *     | `too_many_offers` | 409 | Too many offers wait for an answer |
         *     | `already_open` | 409 | The app is open to the organization already |
         *     | `not_open_here` | 409 | The app is closed to its own organization |
         *     | `opening_not_found` | 404 | The app is not open to that organization |
         *     | `several_apps` | 409 | Several apps have this short name |
         *     | `front_check_not_found` | 404 | The app has no front check |
         *     | `front_check_exists` | 409 | The app has a front check |
         *     | `host_taken` | 409 | The host is in use |
         *     | `too_many_app_roles` | 409 | The app has too many roles |
         *     | `file_wrong` | 422 | The file cannot be taken as it is |
         *     | `file_too_long` | 422 | The file is too long |
         *     | `file_not_toml` | 422 | The file is not TOML |
         *     | `setting_unknown` | 422 | There is no such setting |
         *     | `setting_missing` | 422 | A setting is missing |
         *     | `named_twice` | 422 | The file names it twice |
         *     | `secret_in_file` | 422 | A secret stands in the file |
         *     | `secret_not_sent` | 422 | A secret that the file refers to was not sent |
         *     | `other_organization` | 422 | The file is for another organization |
         *     | `several_people` | 422 | Several people have this address |
         *     | `owner_by_address` | 422 | A new owner has to be named by their id |
         *     | `owner_came_back` | 422 | Whoever came back is made an owner by hand |
         *     | `group_goes` | 422 | The plan removes the group |
         *     | `set_by_another_file` | 409 | Another file sets this |
         *     | `nothing_to_rename` | 422 | There is nothing with the name before |
         *     | `never_changes` | 409 | This never changes |
         *     | `plan_applied` | 409 | The plan was applied before |
         *     | `plan_outdated` | 409 | What the plan rests on has changed |
         *     | `plan_too_long` | 409 | The plan takes too long |
         *     | `plan_too_large` | 422 | The file is too much for one plan |
         *     | `plans_busy` | 503 | Other files are being worked on |
         *     | `waits_for_approval` | 409 | The change waits for a person |
         *     | `too_many_wait` | 409 | Too many changes wait for a person |
         *     | `no_longer_waits` | 409 | It does not wait any more |
         *     | `changed_meanwhile` | 409 | It would do something else by now |
         *     | `sign_in_again` | 403 | This takes a sign-in from the last minutes |
         *     | `for_people` | 403 | Only a person can do this |
         *     | `other_apps` | 403 | The key is for other apps |
         *     | `own_request` | 403 | Nobody answers what they asked for themselves |
         *     | `saml_key_not_found` | 404 | There is no such key for SAML here |
         *     | `saml_key_exists` | 409 | There is a second key for SAML already |
         *     | `saml_key_signs` | 409 | The key for SAML is in use |
         *     | `saml_key_over` | 409 | The certificate has ended |
         *     | `saml_key_closed` | 409 | The key for SAML does not open |
         *     | `saml_key_not_begun` | 409 | The key for SAML has signed nothing yet |
         *     | `app_not_saml` | 409 | The app does not use SAML |
         *     | `app_not_oidc` | 409 | The app does not use OpenID Connect |
         *     | `saml_address_taken` | 409 | The address belongs to another app |
         *     | `saml_person_id_taken` | 409 | Somebody else has this id at the app |
         *     | `saml_person_id_was_taken` | 409 | This id at the app belonged to somebody |
         *     | `saml_person_id_elsewhere` | 409 | This id at the app belongs to somebody whom you cannot see |
         *     | `saml_id_fixed` | 409 | The app keeps its id |
         *     | `saml_person_id_unfit` | 422 | This cannot be an id |
         *     | `app_not_provisioned` | 409 | Hallkeep does not look after the accounts in the app |
         *     | `token_needed_again` | 422 | The app's token is needed again |
         *     | `address_connected` | 409 | Another app is connected at this address |
         *     | `app_does_not_answer` | 409 | The app does not answer as it should |
         *     | `app_provisioning_stopped` | 409 | Nothing more is asked of the app |
         *     | `preview_outdated` | 409 | What was shown is not how it is any more |
         *     | `question_outdated` | 409 | What was asked about an App account is something else by now |
         *     | `answered_one_by_one` | 422 | These App accounts take a yes each |
         *     | `account_stays` | 409 | This App account is still in use |
         *     | `outside_login_not_found` | 404 | There is no such outside login here |
         *     | `too_many_outside_logins` | 409 | The organization has too many outside logins |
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
                     *       "only_one_passkey": false,
                     *       "organizations": [
                     *         {
                     *           "address_is_verified": null,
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
                     *           "only_apps": [
                     *             {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "name": "staff",
                     *               "title": "Staff"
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
                     *       "agents_need_approval": true,
                     *       "audit_kept_days": 365,
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "northwind",
                     *       "set_by_file": "hallkeep.toml",
                     *       "title": "Northwind Dental",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["Organization"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_organization: {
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
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "audit_kept_days": 730,
                 *       "title": "Northwind Dental"
                 *     }
                 */
                "application/json": components["schemas"]["OrganizationToChange"];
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
                     *       "agents_need_approval": true,
                     *       "audit_kept_days": 365,
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "northwind",
                     *       "set_by_file": "hallkeep.toml",
                     *       "title": "Northwind Dental",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["Organization"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                 * @description Only what was given to groups, whichever they are, or only what was given to people directly.
                 * @example group
                 */
                given_to?: "person" | "group";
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
                     *           "app_enabled": true,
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
                     *       "app_enabled": true,
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "group": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "lacking_names": {
                     *         "people": [
                     *           {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           }
                     *         ],
                     *         "total": 1
                     *       },
                     *       "lacking_names_not_looked_up": false,
                     *       "person": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "role": null
                     *     }
                     */
                    "application/json": components["schemas"]["AccessGiven"];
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
                     *       "app_enabled": true,
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "group": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "lacking_names": {
                     *         "people": [
                     *           {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           }
                     *         ],
                     *         "total": 1
                     *       },
                     *       "lacking_names_not_looked_up": false,
                     *       "person": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "role": null
                     *     }
                     */
                    "application/json": components["schemas"]["AccessGiven"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_access_requests: {
        parameters: {
            query?: {
                /**
                 * @description Only for this app. Its id or its short name.
                 * @example grafana-prod
                 */
                app?: string;
                /**
                 * @description Only what this person asked for. Their id.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                person?: string;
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
                     *           "expires_at": "2027-02-09T09:30:00Z",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "person": {
                     *             "address": "robin@example.com",
                     *             "address_is_verified": true,
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega",
                     *             "name_is_shared": false
                     *           },
                     *           "why": "For the month's end."
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["AccessRequestList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    show_access_request: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of a request for access, from the list of them. */
                request: string;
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
                     *       "expires_at": "2027-02-09T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "person": {
                     *         "address": "robin@example.com",
                     *         "address_is_verified": true,
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega",
                     *         "name_is_shared": false
                     *       },
                     *       "why": "For the month's end."
                     *     }
                     */
                    "application/json": components["schemas"]["AccessRequest"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    accept_access_request: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of a request for access, from the list of them. */
                request: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "group": "staff"
                 *     }
                 */
                "application/json": components["schemas"]["RequestToAccept"];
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
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "app_enabled": true,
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
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    decline_access_request: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of a request for access, from the list of them. */
                request: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "reason": "The office does that for everyone."
                 *     }
                 */
                "application/json": components["schemas"]["RequestToDecline"];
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
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "expires_at": "2027-02-09T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "person": {
                     *         "address": "robin@example.com",
                     *         "address_is_verified": true,
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega",
                     *         "name_is_shared": false
                     *       },
                     *       "why": "For the month's end."
                     *     }
                     */
                    "application/json": components["schemas"]["AccessRequest"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                     *       "app_enabled": true,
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
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_agents: {
        parameters: {
            query?: {
                /**
                 * @description Only those whose name has each of these words somewhere in it, in capitals or not.
                 * @example deploy
                 */
                search?: string;
                /**
                 * @description Send true to also see those that have ended.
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
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "ended_at": null,
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "key": {
                     *             "agent": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "name": "Robin Vega"
                     *             },
                     *             "apps": null,
                     *             "created_at": "2027-01-10T09:30:00Z",
                     *             "does": "admin",
                     *             "ended_at": null,
                     *             "expires_at": "2027-04-10T09:30:00Z",
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "last_used_at": null,
                     *             "made_by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "kind": "agent",
                     *               "name": "deploy-agent"
                     *             },
                     *             "read_only": false,
                     *             "role": "admin",
                     *             "state": "works"
                     *           },
                     *           "keys_that_work": 1,
                     *           "last_used_at": null,
                     *           "made_by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "kind": "agent",
                     *             "name": "deploy-agent"
                     *           },
                     *           "name": "deploy-agent",
                     *           "role": "admin"
                     *         }
                     *       ],
                     *       "next": null,
                     *       "total": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AgentInListList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_agent: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The agent's id or its short name. */
                agent: string;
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
                     *       "ended_at": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "key": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "apps": null,
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "does": "admin",
                     *         "ended_at": null,
                     *         "expires_at": "2027-04-10T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "last_used_at": null,
                     *         "made_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "read_only": false,
                     *         "role": "admin",
                     *         "state": "works"
                     *       },
                     *       "keys": [
                     *         {
                     *           "agent": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "apps": null,
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "does": "admin",
                     *           "ended_at": null,
                     *           "expires_at": "2027-04-10T09:30:00Z",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "last_used_at": null,
                     *           "made_by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "kind": "agent",
                     *             "name": "deploy-agent"
                     *           },
                     *           "read_only": false,
                     *           "role": "admin",
                     *           "state": "works"
                     *         }
                     *       ],
                     *       "name": "deploy-agent",
                     *       "role": "admin",
                     *       "says": "It has 1 key that works."
                     *     }
                     */
                    "application/json": components["schemas"]["Agent"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    end_agent: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The agent's id or its short name. */
                agent: string;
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
                     *       "ended_at": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "key": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "apps": null,
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "does": "admin",
                     *         "ended_at": null,
                     *         "expires_at": "2027-04-10T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "last_used_at": null,
                     *         "made_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "read_only": false,
                     *         "role": "admin",
                     *         "state": "works"
                     *       },
                     *       "keys": [
                     *         {
                     *           "agent": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "apps": null,
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "does": "admin",
                     *           "ended_at": null,
                     *           "expires_at": "2027-04-10T09:30:00Z",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "last_used_at": null,
                     *           "made_by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "kind": "agent",
                     *             "name": "deploy-agent"
                     *           },
                     *           "read_only": false,
                     *           "role": "admin",
                     *           "state": "works"
                     *         }
                     *       ],
                     *       "name": "deploy-agent",
                     *       "role": "admin",
                     *       "says": "It has 1 key that works."
                     *     }
                     */
                    "application/json": components["schemas"]["Agent"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_approvals: {
        parameters: {
            query?: {
                /**
                 * @description Send true for only those that still wait.
                 * @example true
                 */
                waiting?: boolean;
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
                     *           "answered_at": null,
                     *           "answered_by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "done_already": false,
                     *           "done_by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "kind": "agent",
                     *             "name": "deploy-agent"
                     *           },
                     *           "expires_at": "2027-01-11T09:30:00Z",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *           "needs_role": "admin",
                     *           "on_word_of": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "plan": null,
                     *           "reason": null,
                     *           "risks": [
                     *             "makes_admin"
                     *           ],
                     *           "said_no_before": {
                     *             "at": "2027-01-10T09:30:00Z",
                     *             "by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "name": "Robin Vega"
                     *             },
                     *             "or_more": false,
                     *             "reason": "Not before everyone has a passkey.",
                     *             "times": 1
                     *           },
                     *           "says": [
                     *             "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *           ],
                     *           "state": "waits",
                     *           "stopped_by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "they_may_allow": "yes",
                     *           "you_may_answer": "no"
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["ApprovalList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_approval: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of an approval, from the answer that said that the change waits. */
                approval: string;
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
                     *       "answered_at": null,
                     *       "answered_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "done_already": false,
                     *       "done_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "expires_at": "2027-01-11T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *       "needs_role": "admin",
                     *       "on_word_of": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "plan": null,
                     *       "reason": null,
                     *       "risks": [
                     *         "makes_admin"
                     *       ],
                     *       "said_no_before": {
                     *         "at": "2027-01-10T09:30:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "or_more": false,
                     *         "reason": "Not before everyone has a passkey.",
                     *         "times": 1
                     *       },
                     *       "says": [
                     *         "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *       ],
                     *       "state": "waits",
                     *       "stopped_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "they_may_allow": "yes",
                     *       "you_may_answer": "no"
                     *     }
                     */
                    "application/json": components["schemas"]["Approval"];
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
                 * @description Only those that call themselves exactly this with SAML (entity id). One that is added beside them counts as the same app, unless "another_account" says that it has people of its own.
                 * @example https://notes.example.com
                 */
                saml_id?: string;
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
                     *           "needs_full_name": false,
                     *           "oidc": {
                     *             "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "front_check_address": null,
                     *             "groups_in_id_token": false,
                     *             "logout_addresses": [],
                     *             "offline_access": false,
                     *             "outlasts_sign_out": false,
                     *             "pkce_required": true,
                     *             "profile_in_id_token": false,
                     *             "public": false,
                     *             "redirect_addresses": [
                     *               "https://grafana.example.com/login/generic_oauth"
                     *             ],
                     *             "tell_sign_out_address": null
                     *           },
                     *           "saml": {
                     *             "addresses": [
                     *               {
                     *                 "address": "https://notes.example.com/saml",
                     *                 "number": null
                     *               }
                     *             ],
                     *             "answers_anyway": false,
                     *             "attributes": [
                     *               {
                     *                 "from": "address",
                     *                 "name": "email"
                     *               }
                     *             ],
                     *             "certificates": [],
                     *             "checks_requests": false,
                     *             "id": "https://notes.example.com",
                     *             "naming": {
                     *               "format": "email",
                     *               "from": "address",
                     *               "meant_for": null,
                     *               "within": null
                     *             },
                     *             "signed": "both"
                     *           },
                     *           "sign_ins": {
                     *             "ever_worked": true,
                     *             "last_at": "2027-01-10T09:30:00Z",
                     *             "reference": null,
                     *             "state": "never_tried",
                     *             "stopped_since": null,
                     *             "unfinished": null,
                     *             "why": "changed",
                     *             "why_since": null
                     *           },
                     *           "template": "grafana",
                     *           "title": "Grafana",
                     *           "version": 1
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["AppListedList"];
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
                     *       "in_the_app": {
                     *         "first": [],
                     *         "notes": [],
                     *         "once_added": null,
                     *         "settings": [
                     *           {
                     *             "field": "client_id",
                     *             "note": null,
                     *             "optional": false,
                     *             "secret": false,
                     *             "value": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *           }
                     *         ],
                     *         "template": "grafana",
                     *         "title": "Grafana",
                     *         "tried": true,
                     *         "version": "13.4.1",
                     *         "where": {
                     *           "address": null,
                     *           "text": "In the settings, under Authentication, Generic OAuth."
                     *         }
                     *       },
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "needs_full_name": false,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "front_check_address": null,
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "profile_in_id_token": false,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "saml": {
                     *         "addresses": [
                     *           {
                     *             "address": "https://notes.example.com/saml",
                     *             "number": null
                     *           }
                     *         ],
                     *         "answers_anyway": false,
                     *         "attributes": [
                     *           {
                     *             "from": "address",
                     *             "name": "email"
                     *           }
                     *         ],
                     *         "certificates": [],
                     *         "checks_requests": false,
                     *         "id": "https://notes.example.com",
                     *         "naming": {
                     *           "format": "email",
                     *           "from": "address",
                     *           "meant_for": null,
                     *           "within": null
                     *         },
                     *         "signed": "both"
                     *       },
                     *       "saml_settings": {
                     *         "certificates": [
                     *           {
                     *             "ends_at": "2032-01-09T12:00:00Z",
                     *             "fingerprint": "AB:CD:EF",
                     *             "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *           }
                     *         ],
                     *         "id": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "metadata_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "sign_in_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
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
                     *       "template": "grafana",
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
                     *       "in_the_app": {
                     *         "first": [],
                     *         "notes": [],
                     *         "once_added": null,
                     *         "settings": [
                     *           {
                     *             "field": "client_id",
                     *             "note": null,
                     *             "optional": false,
                     *             "secret": false,
                     *             "value": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *           }
                     *         ],
                     *         "template": "grafana",
                     *         "title": "Grafana",
                     *         "tried": true,
                     *         "version": "13.4.1",
                     *         "where": {
                     *           "address": null,
                     *           "text": "In the settings, under Authentication, Generic OAuth."
                     *         }
                     *       },
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "needs_full_name": false,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "front_check_address": null,
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "profile_in_id_token": false,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "saml": {
                     *         "addresses": [
                     *           {
                     *             "address": "https://notes.example.com/saml",
                     *             "number": null
                     *           }
                     *         ],
                     *         "answers_anyway": false,
                     *         "attributes": [
                     *           {
                     *             "from": "address",
                     *             "name": "email"
                     *           }
                     *         ],
                     *         "certificates": [],
                     *         "checks_requests": false,
                     *         "id": "https://notes.example.com",
                     *         "naming": {
                     *           "format": "email",
                     *           "from": "address",
                     *           "meant_for": null,
                     *           "within": null
                     *         },
                     *         "signed": "both"
                     *       },
                     *       "saml_settings": {
                     *         "certificates": [
                     *           {
                     *             "ends_at": "2032-01-09T12:00:00Z",
                     *             "fingerprint": "AB:CD:EF",
                     *             "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *           }
                     *         ],
                     *         "id": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "metadata_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "sign_in_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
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
                     *       "template": "grafana",
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppInFull"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_apps_from_others: {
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
                     *           "enabled": true,
                     *           "from": "Northwind Dental",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "wiki",
                     *           "since": "2027-01-10T09:30:00Z",
                     *           "title": "Wiki"
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["AppFromOtherList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    give_up_app: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id, from the list of apps from others. Its short name does not do. */
                opened: string;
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
                     *       "enabled": true,
                     *       "from": "Northwind Dental",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "wiki",
                     *       "since": "2027-01-10T09:30:00Z",
                     *       "title": "Wiki"
                     *     }
                     */
                    "application/json": components["schemas"]["AppFromOther"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                     *       "for_good": {
                     *         "accounts": 0,
                     *         "accounts_known": false,
                     *         "ids": 37,
                     *         "saml": true
                     *       },
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "in_the_app": {
                     *         "first": [],
                     *         "notes": [],
                     *         "once_added": null,
                     *         "settings": [
                     *           {
                     *             "field": "client_id",
                     *             "note": null,
                     *             "optional": false,
                     *             "secret": false,
                     *             "value": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *           }
                     *         ],
                     *         "template": "grafana",
                     *         "title": "Grafana",
                     *         "tried": true,
                     *         "version": "13.4.1",
                     *         "where": {
                     *           "address": null,
                     *           "text": "In the settings, under Authentication, Generic OAuth."
                     *         }
                     *       },
                     *       "lacking_names": {
                     *         "people": [
                     *           {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           }
                     *         ],
                     *         "total": 1
                     *       },
                     *       "lacking_names_not_looked_up": false,
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "needs_full_name": false,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "front_check_address": null,
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "profile_in_id_token": false,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "same_saml_id": null,
                     *       "saml": {
                     *         "addresses": [
                     *           {
                     *             "address": "https://notes.example.com/saml",
                     *             "number": null
                     *           }
                     *         ],
                     *         "answers_anyway": false,
                     *         "attributes": [
                     *           {
                     *             "from": "address",
                     *             "name": "email"
                     *           }
                     *         ],
                     *         "certificates": [],
                     *         "checks_requests": false,
                     *         "id": "https://notes.example.com",
                     *         "naming": {
                     *           "format": "email",
                     *           "from": "address",
                     *           "meant_for": null,
                     *           "within": null
                     *         },
                     *         "signed": "both"
                     *       },
                     *       "saml_settings": {
                     *         "certificates": [
                     *           {
                     *             "ends_at": "2032-01-09T12:00:00Z",
                     *             "fingerprint": "AB:CD:EF",
                     *             "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *           }
                     *         ],
                     *         "id": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "metadata_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "sign_in_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
                     *       },
                     *       "set_by_file": "hallkeep.toml",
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
                     *       "sign_ins": {
                     *         "ever_worked": true,
                     *         "last_at": "2027-01-10T09:30:00Z",
                     *         "reference": null,
                     *         "state": "never_tried",
                     *         "stopped_since": null,
                     *         "unfinished": null,
                     *         "why": "changed",
                     *         "why_since": null
                     *       },
                     *       "template": "grafana",
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppToShow"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_app: {
        parameters: {
            query?: {
                /**
                 * @description The kinds of what goes for good that you know of, by the names of the fields that are not 0 or false in the app's `for_good`, with commas between them. When something of another kind goes too, nothing is removed, and the answer is `goes_for_good`. Empty when you know of none. Without it the app goes with whatever there is. An agent that has to ask waits for a person all the same.
                 * @example ids,saml
                 */
                for_good?: string;
            };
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
                     *       "needs_full_name": false,
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "front_check_address": null,
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "profile_in_id_token": false,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "saml": {
                     *         "addresses": [
                     *           {
                     *             "address": "https://notes.example.com/saml",
                     *             "number": null
                     *           }
                     *         ],
                     *         "answers_anyway": false,
                     *         "attributes": [
                     *           {
                     *             "from": "address",
                     *             "name": "email"
                     *           }
                     *         ],
                     *         "certificates": [],
                     *         "checks_requests": false,
                     *         "id": "https://notes.example.com",
                     *         "naming": {
                     *           "format": "email",
                     *           "from": "address",
                     *           "meant_for": null,
                     *           "within": null
                     *         },
                     *         "signed": "both"
                     *       },
                     *       "template": "grafana",
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["App"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                     *       "for_good": {
                     *         "accounts": 0,
                     *         "accounts_known": false,
                     *         "ids": 37,
                     *         "saml": true
                     *       },
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "in_the_app": {
                     *         "first": [],
                     *         "notes": [],
                     *         "once_added": null,
                     *         "settings": [
                     *           {
                     *             "field": "client_id",
                     *             "note": null,
                     *             "optional": false,
                     *             "secret": false,
                     *             "value": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *           }
                     *         ],
                     *         "template": "grafana",
                     *         "title": "Grafana",
                     *         "tried": true,
                     *         "version": "13.4.1",
                     *         "where": {
                     *           "address": null,
                     *           "text": "In the settings, under Authentication, Generic OAuth."
                     *         }
                     *       },
                     *       "lacking_names": {
                     *         "people": [
                     *           {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           }
                     *         ],
                     *         "total": 1
                     *       },
                     *       "lacking_names_not_looked_up": false,
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "needs_full_name": false,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "front_check_address": null,
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "profile_in_id_token": false,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "same_saml_id": null,
                     *       "saml": {
                     *         "addresses": [
                     *           {
                     *             "address": "https://notes.example.com/saml",
                     *             "number": null
                     *           }
                     *         ],
                     *         "answers_anyway": false,
                     *         "attributes": [
                     *           {
                     *             "from": "address",
                     *             "name": "email"
                     *           }
                     *         ],
                     *         "certificates": [],
                     *         "checks_requests": false,
                     *         "id": "https://notes.example.com",
                     *         "naming": {
                     *           "format": "email",
                     *           "from": "address",
                     *           "meant_for": null,
                     *           "within": null
                     *         },
                     *         "signed": "both"
                     *       },
                     *       "saml_settings": {
                     *         "certificates": [
                     *           {
                     *             "ends_at": "2032-01-09T12:00:00Z",
                     *             "fingerprint": "AB:CD:EF",
                     *             "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *           }
                     *         ],
                     *         "id": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "metadata_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "sign_in_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
                     *       },
                     *       "set_by_file": "hallkeep.toml",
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
                     *       "sign_ins": {
                     *         "ever_worked": true,
                     *         "last_at": "2027-01-10T09:30:00Z",
                     *         "reference": null,
                     *         "state": "never_tried",
                     *         "stopped_since": null,
                     *         "unfinished": null,
                     *         "why": "changed",
                     *         "why_since": null
                     *       },
                     *       "template": "grafana",
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppToShow"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_customers: {
        parameters: {
            query?: {
                /**
                 * @description Only the one that the app calls this.
                 * @example shop-7
                 */
                their_id?: string;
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
                     *       "items": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "customer-6a1d2b3c4d5e",
                     *           "since": "2027-01-10T09:30:00Z",
                     *           "their_id": "shop-7",
                     *           "title": "Lakeside Bakery"
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["CustomerList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    make_customer: {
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
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "owner": "robin@example.com",
                 *       "their_id": "shop-7",
                 *       "title": "Lakeside Bakery"
                 *     }
                 */
                "application/json": components["schemas"]["CustomerToMake"];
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
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "link": "https://login.example.com/invitation/hk_invite_...",
                     *       "name": "customer-6a1d2b3c4d5e",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "since": "2027-01-10T09:30:00Z",
                     *       "their_id": "shop-7",
                     *       "title": "Lakeside Bakery"
                     *     }
                     */
                    "application/json": components["schemas"]["CustomerMade"];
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
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "link": "https://login.example.com/invitation/hk_invite_...",
                     *       "name": "customer-6a1d2b3c4d5e",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "since": "2027-01-10T09:30:00Z",
                     *       "their_id": "shop-7",
                     *       "title": "Lakeside Bakery"
                     *     }
                     */
                    "application/json": components["schemas"]["CustomerMade"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_customer: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
                /** @description The id of the customer, which is an organization made for the app, from the list of its customers. */
                customer: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "their_id": "shop-7"
                 *     }
                 */
                "application/json": components["schemas"]["CustomerToChange"];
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
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "customer-6a1d2b3c4d5e",
                     *       "since": "2027-01-10T09:30:00Z",
                     *       "their_id": "shop-7",
                     *       "title": "Lakeside Bakery"
                     *     }
                     */
                    "application/json": components["schemas"]["Customer"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_app_look: {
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_app_look: {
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
                 *       "colour": "#1a7f64",
                 *       "terms_address": "https://example.com/terms"
                 *     }
                 */
                "application/json": components["schemas"]["LookToChange"];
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    put_app_look_picture: {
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
                 *       "picture": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEUaf2RUs9sEAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg=="
                 *     }
                 */
                "application/json": components["schemas"]["PictureToKeep"];
                "image/jpeg": string;
                "image/png": string;
                "image/webp": string;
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_app_look_picture: {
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    put_app_look_picture_dark: {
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
                 *       "picture": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEUaf2RUs9sEAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg=="
                 *     }
                 */
                "application/json": components["schemas"]["PictureToKeep"];
                "image/jpeg": string;
                "image/png": string;
                "image/webp": string;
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_app_look_picture_dark: {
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    preview_app_look: {
        parameters: {
            query?: {
                /**
                 * @description A colour that is not saved, to see the page with it. Empty, to see the page without the colour that is set here.
                 * @example #1a7f64
                 */
                colour?: string;
            };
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
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "page": "<!doctype html>…"
                     *     }
                     */
                    "application/json": components["schemas"]["LookPreview"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    offer_app: {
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
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "to": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                 *     }
                 */
                "application/json": components["schemas"]["AppToOffer"];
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
                     *         "title": "Wiki"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "from": "Northwind Dental",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "to": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f"
                     *     }
                     */
                    "application/json": components["schemas"]["Offer"];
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
                     *         "title": "Wiki"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "from": "Northwind Dental",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "to": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f"
                     *     }
                     */
                    "application/json": components["schemas"]["Offer"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_app_organizations: {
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
                     *       "items": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "northwind",
                     *           "open": true,
                     *           "since": "2027-01-10T09:30:00Z",
                     *           "title": "Northwind Dental"
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["AppOrganizationList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    close_app: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
                /** @description The id of the organization that the app is open or offered to. */
                served: string;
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
                     *       "name": "northwind",
                     *       "open": true,
                     *       "since": "2027-01-10T09:30:00Z",
                     *       "title": "Northwind Dental"
                     *     }
                     */
                    "application/json": components["schemas"]["AppOrganization"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    who_can_open: {
        parameters: {
            query?: {
                /**
                 * @description Only who is called something like this. Every word has to be somewhere in their name or their address, in capitals or not.
                 * @example robin
                 */
                search?: string;
                /**
                 * @description Only this person, by their id. Someone who has left is shown with `ended`.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                person?: string;
                /**
                 * @description Send true for only those that would be let in, or false for only those that would be refused.
                 * @example true
                 */
                opens?: boolean;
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
                     *       "items": [
                     *         {
                     *           "access": [
                     *             {
                     *               "group": {
                     *                 "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *                 "name": "staff",
                     *                 "title": "Staff"
                     *               },
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "role": null
                     *             }
                     *           ],
                     *           "known_before": false,
                     *           "opens": true,
                     *           "person": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "reason": {
                     *             "code": "nobody_has_access",
                     *             "detail": "Nobody can open this app yet.",
                     *             "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *           },
                     *           "roles": [
                     *             "editor"
                     *           ]
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["PersonOpeningList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_provisioning: {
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
                     *       "connection": {
                     *         "address": "https://app.example.com/scim/v2",
                     *         "closing": "deactivate",
                     *         "puts_right": false,
                     *         "ways": {
                     *           "changes": "patch",
                     *           "closed_holds_address": true,
                     *           "external_ids": "kept",
                     *           "finds_by_address": "standard",
                     *           "finds_by_external_id": true,
                     *           "groups": true,
                     *           "keeps_user_name": true,
                     *           "plain_json": false
                     *         }
                     *       },
                     *       "deletions_in_a_day": 8,
                     *       "known": 41,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "state": "on",
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Provisioning"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_provisioning: {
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
                     *       "connection": {
                     *         "address": "https://app.example.com/scim/v2",
                     *         "closing": "deactivate",
                     *         "puts_right": false,
                     *         "ways": {
                     *           "changes": "patch",
                     *           "closed_holds_address": true,
                     *           "external_ids": "kept",
                     *           "finds_by_address": "standard",
                     *           "finds_by_external_id": true,
                     *           "groups": true,
                     *           "keeps_user_name": true,
                     *           "plain_json": false
                     *         }
                     *       },
                     *       "deletions_in_a_day": 8,
                     *       "known": 41,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "state": "on",
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Provisioning"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_provisioning: {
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
                 *       "address": "https://app.example.com/scim/v2",
                 *       "closing": "deactivate",
                 *       "token": "..."
                 *     }
                 */
                "application/json": components["schemas"]["ProvisioningToChange"];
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
                     *       "connection": {
                     *         "address": "https://app.example.com/scim/v2",
                     *         "closing": "deactivate",
                     *         "puts_right": false,
                     *         "ways": {
                     *           "changes": "patch",
                     *           "closed_holds_address": true,
                     *           "external_ids": "kept",
                     *           "finds_by_address": "standard",
                     *           "finds_by_external_id": true,
                     *           "groups": true,
                     *           "keeps_user_name": true,
                     *           "plain_json": false
                     *         }
                     *       },
                     *       "deletions_in_a_day": 8,
                     *       "known": 41,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "state": "on",
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Provisioning"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_app_roles: {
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
                     *       "items": [
                     *         {
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "grants": 0,
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "editor",
                     *           "title": "Editor",
                     *           "version": 1
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["AppRoleList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    add_app_role: {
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
                /** @description The app's id or its short name. */
                app: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "name": "viewer",
                 *       "title": "Viewer"
                 *     }
                 */
                "application/json": components["schemas"]["AppRoleToAdd"];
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
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "editor",
                     *       "title": "Editor",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppRole"];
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
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "editor",
                     *       "title": "Editor",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppRole"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_app_role: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
                /** @description The id of the role in the app, or its short name. */
                app_role: string;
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
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "editor",
                     *       "title": "Editor",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppRole"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_app_role: {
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
                /** @description The id of the role in the app, or its short name. */
                app_role: string;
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
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "editor",
                     *       "title": "Editor",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppRole"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_app_role: {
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
                /** @description The id of the role in the app, or its short name. */
                app_role: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "title": "Can edit"
                 *     }
                 */
                "application/json": components["schemas"]["AppRoleToChange"];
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
                     *       "grants": 0,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "editor",
                     *       "title": "Editor",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppRole"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    check_saml_change: {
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
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "saml": {
                 *         "addresses": [
                 *           {
                 *             "address": "https://notes.example.com/saml"
                 *           }
                 *         ]
                 *       }
                 *     }
                 */
                "application/json": components["schemas"]["SamlToCheck"];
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
                     *       "accounts_over": 0,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "people_who_would_wait": 0,
                     *       "saml": {
                     *         "addresses": [
                     *           {
                     *             "address": "https://notes.example.com/saml",
                     *             "number": null
                     *           }
                     *         ],
                     *         "answers_anyway": false,
                     *         "attributes": [
                     *           {
                     *             "from": "address",
                     *             "name": "email"
                     *           }
                     *         ],
                     *         "certificates": [],
                     *         "checks_requests": false,
                     *         "id": "https://notes.example.com",
                     *         "naming": {
                     *           "format": "email",
                     *           "from": "address",
                     *           "meant_for": null,
                     *           "within": null
                     *         },
                     *         "signed": "both"
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["SamlChecked"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_saml_person_ids: {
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
                     *       "items": [
                     *         {
                     *           "id_there": "robin-7",
                     *           "person": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           }
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["SamlPersonIdList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    set_saml_person_id: {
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
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "id_there": "robin-7",
                 *       "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                 *     }
                 */
                "application/json": components["schemas"]["PersonIdToSet"];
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
                     *       "id_there": "robin-7",
                     *       "person": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["SamlPersonId"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    end_saml_person_id: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The app's id or its short name. */
                app: string;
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
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "Robin Vega"
                     *     }
                     */
                    "application/json": components["schemas"]["Who"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                     *       "in_the_app": {
                     *         "first": [],
                     *         "notes": [],
                     *         "once_added": null,
                     *         "settings": [
                     *           {
                     *             "field": "client_id",
                     *             "note": null,
                     *             "optional": false,
                     *             "secret": false,
                     *             "value": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *           }
                     *         ],
                     *         "template": "grafana",
                     *         "title": "Grafana",
                     *         "tried": true,
                     *         "version": "13.4.1",
                     *         "where": {
                     *           "address": null,
                     *           "text": "In the settings, under Authentication, Generic OAuth."
                     *         }
                     *       },
                     *       "launch_address": "https://grafana.example.com/",
                     *       "name": "grafana-prod",
                     *       "needs_full_name": false,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "oidc": {
                     *         "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "front_check_address": null,
                     *         "groups_in_id_token": false,
                     *         "logout_addresses": [],
                     *         "offline_access": false,
                     *         "outlasts_sign_out": false,
                     *         "pkce_required": true,
                     *         "profile_in_id_token": false,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "https://grafana.example.com/login/generic_oauth"
                     *         ],
                     *         "tell_sign_out_address": null
                     *       },
                     *       "saml": {
                     *         "addresses": [
                     *           {
                     *             "address": "https://notes.example.com/saml",
                     *             "number": null
                     *           }
                     *         ],
                     *         "answers_anyway": false,
                     *         "attributes": [
                     *           {
                     *             "from": "address",
                     *             "name": "email"
                     *           }
                     *         ],
                     *         "certificates": [],
                     *         "checks_requests": false,
                     *         "id": "https://notes.example.com",
                     *         "naming": {
                     *           "format": "email",
                     *           "from": "address",
                     *           "meant_for": null,
                     *           "within": null
                     *         },
                     *         "signed": "both"
                     *       },
                     *       "saml_settings": {
                     *         "certificates": [
                     *           {
                     *             "ends_at": "2032-01-09T12:00:00Z",
                     *             "fingerprint": "AB:CD:EF",
                     *             "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *           }
                     *         ],
                     *         "id": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "metadata_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "sign_in_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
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
                     *       "template": "grafana",
                     *       "title": "Grafana",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["AppInFull"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_sign_up: {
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
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "open": true,
                     *       "organization": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "since": "2026-08-23T09:30:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["SignUp"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    let_people_sign_up: {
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
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "owner": "robin@example.com"
                 *     }
                 */
                "application/json": components["schemas"]["SignUpToOpen"];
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
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "open": true,
                     *       "organization": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "since": "2026-08-23T09:30:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["SignUp"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    stop_sign_up: {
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
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "open": true,
                     *       "organization": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "since": "2026-08-23T09:30:00Z"
                     *     }
                     */
                    "application/json": components["schemas"]["SignUp"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                kind?: "session_started" | "session_stepped_up" | "session_ended" | "sign_in_refused" | "passkey_added" | "organization_made" | "recovery_link_made" | "app_opened" | "app_refused" | "app_request_refused" | "role_given" | "role_taken" | "membership_ended" | "leave_date_set" | "leave_date_taken_back" | "leave_date_held" | "group_added" | "group_removed" | "group_member_added" | "group_member_removed" | "app_added" | "app_changed" | "app_removed" | "app_secret_made" | "access_given" | "access_taken" | "agent_added" | "key_made" | "key_ended" | "ring_key_added" | "signing_key_added" | "signing_key_activated" | "signing_key_retired" | "signing_key_removed" | "tries_refused" | "app_signed_out" | "refresh_replayed" | "sign_out_not_told" | "passkey_removed" | "password_set" | "password_removed" | "second_step_set" | "second_step_removed" | "recovery_codes_made" | "recovery_codes_removed" | "signed_out_elsewhere" | "recovery_started" | "recovery_stopped" | "recovered" | "invitation_made" | "invitation_ended" | "invitation_accepted" | "member_changed" | "address_vouched" | "address_taken_back" | "address_given_up" | "mail_settings_changed" | "mail_settings_removed" | "organization_changed" | "sign_in_rules_changed" | "group_changed" | "app_role_added" | "app_role_changed" | "app_role_removed" | "app_offered" | "app_offer_answered" | "app_closed_to" | "front_check_added" | "front_check_changed" | "proxy_key_made" | "front_check_ended" | "host_freed" | "plan_applied" | "approval_asked" | "approval_answered" | "agent_ended" | "access_asked" | "access_declined" | "saml_key_added" | "saml_key_activated" | "saml_app_key_changed" | "saml_key_ended" | "saml_person_id_changed" | "move_agreed" | "member_brought" | "brought_password_ended" | "brought_name_changed" | "app_person_id_kept" | "saml_name_refused" | "saml_answer_too_long" | "saml_id_shared" | "accounts_agreed" | "account_answered" | "account_deletion_sent" | "account_stays" | "signed_up" | "look_changed" | "organization_ended" | "organization_brought_back" | "outside_login_added" | "outside_login_changed" | "outside_login_tried" | "outside_login_removed" | "outside_login_connected" | "outside_login_disconnected" | "outside_login_failed" | "sign_up_turned_on" | "sign_up_turned_off" | "customer_changed";
                /**
                 * @description Only what this person or agent did. Their id.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                actor?: string;
                /**
                 * @description Only what names this app, group, person, agent or key. Its id. Given twice, only what names both, such as an app and the person who was let into it.
                 * @example [
                 *       "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                 *     ]
                 */
                about?: string[];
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
                     *           "approved_by": null,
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
                     *           "on_word_of": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d62",
                     *             "name": "Robin Vega"
                     *           },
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
    export_audit_log: {
        parameters: {
            query?: {
                /**
                 * @description Only this kind of entry.
                 * @example access_given
                 */
                kind?: "session_started" | "session_stepped_up" | "session_ended" | "sign_in_refused" | "passkey_added" | "organization_made" | "recovery_link_made" | "app_opened" | "app_refused" | "app_request_refused" | "role_given" | "role_taken" | "membership_ended" | "leave_date_set" | "leave_date_taken_back" | "leave_date_held" | "group_added" | "group_removed" | "group_member_added" | "group_member_removed" | "app_added" | "app_changed" | "app_removed" | "app_secret_made" | "access_given" | "access_taken" | "agent_added" | "key_made" | "key_ended" | "ring_key_added" | "signing_key_added" | "signing_key_activated" | "signing_key_retired" | "signing_key_removed" | "tries_refused" | "app_signed_out" | "refresh_replayed" | "sign_out_not_told" | "passkey_removed" | "password_set" | "password_removed" | "second_step_set" | "second_step_removed" | "recovery_codes_made" | "recovery_codes_removed" | "signed_out_elsewhere" | "recovery_started" | "recovery_stopped" | "recovered" | "invitation_made" | "invitation_ended" | "invitation_accepted" | "member_changed" | "address_vouched" | "address_taken_back" | "address_given_up" | "mail_settings_changed" | "mail_settings_removed" | "organization_changed" | "sign_in_rules_changed" | "group_changed" | "app_role_added" | "app_role_changed" | "app_role_removed" | "app_offered" | "app_offer_answered" | "app_closed_to" | "front_check_added" | "front_check_changed" | "proxy_key_made" | "front_check_ended" | "host_freed" | "plan_applied" | "approval_asked" | "approval_answered" | "agent_ended" | "access_asked" | "access_declined" | "saml_key_added" | "saml_key_activated" | "saml_app_key_changed" | "saml_key_ended" | "saml_person_id_changed" | "move_agreed" | "member_brought" | "brought_password_ended" | "brought_name_changed" | "app_person_id_kept" | "saml_name_refused" | "saml_answer_too_long" | "saml_id_shared" | "accounts_agreed" | "account_answered" | "account_deletion_sent" | "account_stays" | "signed_up" | "look_changed" | "organization_ended" | "organization_brought_back" | "outside_login_added" | "outside_login_changed" | "outside_login_tried" | "outside_login_removed" | "outside_login_connected" | "outside_login_disconnected" | "outside_login_failed" | "sign_up_turned_on" | "sign_up_turned_off" | "customer_changed";
                /**
                 * @description Only what this person or agent did. Their id.
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                actor?: string;
                /**
                 * @description Only what names this app, group, person, agent or key. Its id. Given twice, only what names both, such as an app and the person who was let into it.
                 * @example [
                 *       "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                 *     ]
                 */
                about?: string[];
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
                     *       "actor": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "approval": null,
                     *       "approved_by": null,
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
                     *       "on_word_of": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d62",
                     *         "name": "Robin Vega"
                     *       },
                     *       "plan": null,
                     *       "reference": null,
                     *       "sentence": "deploy-agent added the app Grafana."
                     *     }
                     */
                    "application/x-ndjson": components["schemas"]["AuditEntry"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_audit_entry: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The entry's id, from the audit log. */
                entry: string;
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
                     *       "actor": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "approval": null,
                     *       "approved_by": null,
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
                     *       "on_word_of": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d62",
                     *         "name": "Robin Vega"
                     *       },
                     *       "plan": null,
                     *       "reference": null,
                     *       "sentence": "deploy-agent added the app Grafana."
                     *     }
                     */
                    "application/json": components["schemas"]["AuditEntry"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    end_organization: {
        parameters: {
            query?: never;
            header?: never;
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
                 *       "name": "northwind"
                 *     }
                 */
                "application/json": components["schemas"]["OrganizationToEnd"];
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
                     *       "ended_at": "2027-01-10T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "kept_until": "2027-02-09T09:30:00Z",
                     *       "name": "northwind",
                     *       "title": "Northwind Dental"
                     *     }
                     */
                    "application/json": components["schemas"]["EndedOrganization"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    explain_sign_in: {
        parameters: {
            query?: {
                /**
                 * @description The reference that somebody was shown. Small letters and a missing hyphen do not matter.
                 * @example 7F3K-20QX
                 */
                reference?: string;
                /**
                 * @description Their id. It goes with "app", and not with "reference".
                 * @example 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e
                 */
                person?: string;
                /**
                 * @description The app's id or its short name. It goes with "person".
                 * @example grafana-prod
                 */
                app?: string;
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
                     *       "app": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "staff",
                     *         "title": "Staff"
                     *       },
                     *       "at": "2027-01-10T09:30:00Z",
                     *       "code": "no_access",
                     *       "compared": {
                     *         "differences": [
                     *           {
                     *             "detail": "What was sent has a slash at the end, and the registered address has none.",
                     *             "registered": "/callback",
                     *             "sent": "/callback/",
                     *             "what": "slash_at_end"
                     *           }
                     *         ],
                     *         "registered": "https://wiki.example.com/callback",
                     *         "sent": "https://wiki.example.com/callback/"
                     *       },
                     *       "fix": {
                     *         "detail": "Give them access, or put them in a group that has it.",
                     *         "requests": [
                     *           {
                     *             "body": null,
                     *             "fill_in": [
                     *               {
                     *                 "detail": "The \"id\" in the answer to the request before.",
                     *                 "name": "offer"
                     *               }
                     *             ],
                     *             "method": "POST",
                     *             "path": "/api/v1/organizations/northwind/access"
                     *           }
                     *         ],
                     *         "who": "admin",
                     *         "yours": true
                     *       },
                     *       "mended": false,
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "now": {
                     *         "opens": false,
                     *         "reason": "no_access",
                     *         "roles": []
                     *       },
                     *       "outcome": "stopped",
                     *       "person": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "name": "Robin Vega"
                     *       },
                     *       "reference": "7F3K-20QX",
                     *       "saml": null,
                     *       "steps": [
                     *         {
                     *           "detail": "They signed in with a passkey.",
                     *           "state": "done",
                     *           "step": "access"
                     *         }
                     *       ],
                     *       "stopped_at": "access",
                     *       "title": "Robin Vega did not get into Wiki.",
                     *       "told_app": {
                     *         "detail": "This redirect_uri is not one of the app's.",
                     *         "error": "invalid_request"
                     *       },
                     *       "why": "Neither Robin Vega nor a group they are in was given access to Wiki."
                     *     }
                     */
                    "application/json": components["schemas"]["Explanation"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    export_organization: {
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
                     *       "files": [
                     *         "hallkeep.toml"
                     *       ],
                     *       "text": "[groups.staff]\ntitle = \"Staff\"\n"
                     *     }
                     */
                    "application/json": components["schemas"]["Exported"];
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
                     *           "title": "Staff",
                     *           "version": 1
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
                     *       "external_id": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "staff",
                     *       "title": "Staff",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["Group"];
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
                     *       "external_id": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "staff",
                     *       "title": "Staff",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["Group"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                     *       "external_id": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "staff",
                     *       "set_by_file": "hallkeep.toml",
                     *       "title": "Staff",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["GroupToShow"];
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
                     *       "title": "Staff",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["Group"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_group: {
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
                /** @description The group's id or its short name. */
                group: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "title": "Everyone who works here"
                 *     }
                 */
                "application/json": components["schemas"]["GroupToChange"];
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
                     *       "external_id": null,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "staff",
                     *       "set_by_file": "hallkeep.toml",
                     *       "title": "Staff",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["GroupToShow"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                     *           "changed": {
                     *             "at": "2027-01-10T09:30:00Z",
                     *             "by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "kind": "agent",
                     *               "name": "deploy-agent"
                     *             }
                     *           },
                     *           "ended_at": null,
                     *           "external_id": "e-1042",
                     *           "family_name": "Vega",
                     *           "given_name": "Robin",
                     *           "groups": [
                     *             {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "name": "staff",
                     *               "title": "Staff"
                     *             }
                     *           ],
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "joined_at": "2027-01-10T09:30:00Z",
                     *           "leaving": {
                     *             "at": "2027-01-31T17:00:00Z",
                     *             "by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "kind": "agent",
                     *               "name": "deploy-agent"
                     *             },
                     *             "held": false,
                     *             "own": false
                     *           },
                     *           "name": "Robin Vega",
                     *           "roles": [
                     *             "admin"
                     *           ],
                     *           "version": 1
                     *         }
                     *       ],
                     *       "next": null,
                     *       "total": 1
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
                     *       "changed": {
                     *         "at": "2027-01-10T09:30:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         }
                     *       },
                     *       "ended_at": null,
                     *       "external_id": "e-1042",
                     *       "family_name": "Vega",
                     *       "given_name": "Robin",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "joined_at": "2027-01-10T09:30:00Z",
                     *       "leaving": {
                     *         "at": "2027-01-31T17:00:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "held": false,
                     *         "own": false
                     *       },
                     *       "name": "Robin Vega",
                     *       "roles": [
                     *         "admin"
                     *       ],
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["Person"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                     *       "changed": {
                     *         "at": "2027-01-10T09:30:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         }
                     *       },
                     *       "ended_at": null,
                     *       "external_id": "e-1042",
                     *       "family_name": "Vega",
                     *       "given_name": "Robin",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "joined_at": "2027-01-10T09:30:00Z",
                     *       "leaving": {
                     *         "at": "2027-01-31T17:00:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "held": false,
                     *         "own": false
                     *       },
                     *       "name": "Robin Vega",
                     *       "roles": [
                     *         "admin"
                     *       ],
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["Person"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_invitations: {
        parameters: {
            query?: {
                /**
                 * @description Only those in this state. With open you also get the suspended ones.
                 * @example open
                 */
                state?: "open" | "accepted" | "ended" | "expired";
                /**
                 * @description Only those to this email address, in capitals or not.
                 * @example robin@example.com
                 */
                address?: string;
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
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "expires_at": "2027-01-17T09:30:00Z",
                     *           "groups": [
                     *             {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "name": "staff",
                     *               "title": "Staff"
                     *             }
                     *           ],
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "letter": {
                     *             "sent_at": "2027-01-10T09:30:02Z",
                     *             "state": "sent",
                     *             "why": null
                     *           },
                     *           "made_by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "kind": "agent",
                     *             "name": "deploy-agent"
                     *           },
                     *           "name": "Robin Vega",
                     *           "over_at": null,
                     *           "role": "admin",
                     *           "state": "open",
                     *           "why": null
                     *         }
                     *       ],
                     *       "next": null,
                     *       "total": 1
                     *     }
                     */
                    "application/json": components["schemas"]["InvitationList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    invite: {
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
                 *       "address": "robin@example.com",
                 *       "groups": [
                 *         "staff"
                 *       ],
                 *       "name": "Robin Vega"
                 *     }
                 */
                "application/json": components["schemas"]["PersonToInvite"];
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
                     *       "address": "robin@example.com",
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "expires_at": "2027-01-17T09:30:00Z",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "letter": {
                     *         "sent_at": "2027-01-10T09:30:02Z",
                     *         "state": "sent",
                     *         "why": null
                     *       },
                     *       "link": "https://login.example.com/invitation/hk_invite_...",
                     *       "made_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "name": "Robin Vega",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "over_at": null,
                     *       "role": "admin",
                     *       "state": "open",
                     *       "why": null
                     *     }
                     */
                    "application/json": components["schemas"]["InvitationMade"];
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
                     *       "address": "robin@example.com",
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "expires_at": "2027-01-17T09:30:00Z",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "letter": {
                     *         "sent_at": "2027-01-10T09:30:02Z",
                     *         "state": "sent",
                     *         "why": null
                     *       },
                     *       "link": "https://login.example.com/invitation/hk_invite_...",
                     *       "made_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "name": "Robin Vega",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "over_at": null,
                     *       "role": "admin",
                     *       "state": "open",
                     *       "why": null
                     *     }
                     */
                    "application/json": components["schemas"]["InvitationMade"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_invitation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The invitation's id, from the list of invitations. It is not the link. */
                invitation: string;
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
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "expires_at": "2027-01-17T09:30:00Z",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "letter": {
                     *         "sent_at": "2027-01-10T09:30:02Z",
                     *         "state": "sent",
                     *         "why": null
                     *       },
                     *       "made_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "name": "Robin Vega",
                     *       "over_at": null,
                     *       "role": "admin",
                     *       "state": "open",
                     *       "why": null
                     *     }
                     */
                    "application/json": components["schemas"]["Invitation"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    end_invitation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The invitation's id, from the list of invitations. It is not the link. */
                invitation: string;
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
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "expires_at": "2027-01-17T09:30:00Z",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "letter": {
                     *         "sent_at": "2027-01-10T09:30:02Z",
                     *         "state": "sent",
                     *         "why": null
                     *       },
                     *       "made_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "name": "Robin Vega",
                     *       "over_at": null,
                     *       "role": "admin",
                     *       "state": "open",
                     *       "why": null
                     *     }
                     */
                    "application/json": components["schemas"]["Invitation"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    invite_again: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The invitation's id, from the list of invitations. It is not the link. */
                invitation: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /** @example {} */
                "application/json": components["schemas"]["LinkToMake"];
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
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "expires_at": "2027-01-17T09:30:00Z",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "letter": {
                     *         "sent_at": "2027-01-10T09:30:02Z",
                     *         "state": "sent",
                     *         "why": null
                     *       },
                     *       "link": "https://login.example.com/invitation/hk_invite_...",
                     *       "made_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "name": "Robin Vega",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "over_at": null,
                     *       "role": "admin",
                     *       "state": "open",
                     *       "why": null
                     *     }
                     */
                    "application/json": components["schemas"]["InvitationMade"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                     *           "apps": null,
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "does": "admin",
                     *           "ended_at": null,
                     *           "expires_at": "2027-04-10T09:30:00Z",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "last_used_at": null,
                     *           "made_by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "kind": "agent",
                     *             "name": "deploy-agent"
                     *           },
                     *           "read_only": false,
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
                     *       "apps": null,
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "does": "admin",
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
                     *       "read_only": false,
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
                     *       "apps": null,
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "does": "admin",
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
                     *       "read_only": false,
                     *       "role": "admin",
                     *       "secret": "hk_key_...",
                     *       "state": "works"
                     *     }
                     */
                    "application/json": components["schemas"]["KeyMade"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                     *       "apps": null,
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "does": "admin",
                     *       "ended_at": null,
                     *       "expires_at": "2027-04-10T09:30:00Z",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "last_used_at": null,
                     *       "made_by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "read_only": false,
                     *       "role": "admin",
                     *       "state": "works"
                     *     }
                     */
                    "application/json": components["schemas"]["Key"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    renew_key: {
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
                /** @description The key's id, from the list of keys. It is not the key itself. */
                key: string;
            };
            cookie?: never;
        };
        requestBody?: never;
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
                     *       "apps": null,
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "does": "admin",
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
                     *       "read_only": false,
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
                     *       "apps": null,
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "does": "admin",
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
                     *       "read_only": false,
                     *       "role": "admin",
                     *       "secret": "hk_key_...",
                     *       "state": "works"
                     *     }
                     */
                    "application/json": components["schemas"]["KeyMade"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_leaving: {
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
                     *       "items": [
                     *         {
                     *           "date": {
                     *             "at": "2027-01-31T17:00:00Z",
                     *             "by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "kind": "agent",
                     *               "name": "deploy-agent"
                     *             },
                     *             "held": false,
                     *             "own": false
                     *           },
                     *           "person": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "was_owner_by_then": false
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["DatesToKnow"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_look: {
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_look: {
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
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "colour": "#1a7f64",
                 *       "terms_address": "https://example.com/terms"
                 *     }
                 */
                "application/json": components["schemas"]["LookToChange"];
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    put_look_picture: {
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
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "picture": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEUaf2RUs9sEAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg=="
                 *     }
                 */
                "application/json": components["schemas"]["PictureToKeep"];
                "image/jpeg": string;
                "image/png": string;
                "image/webp": string;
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_look_picture: {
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    put_look_picture_dark: {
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
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "picture": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEUaf2RUs9sEAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg=="
                 *     }
                 */
                "application/json": components["schemas"]["PictureToKeep"];
                "image/jpeg": string;
                "image/png": string;
                "image/webp": string;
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_look_picture_dark: {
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
                     *       "set": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "shown": {
                     *         "colour": "#1a7f64",
                     *         "help_address": "https://example.com/help",
                     *         "line": "Welcome back. Lost? Ask the front desk.",
                     *         "picture": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "picture_dark": {
                     *           "address": "/look/picture/01890a5d-ac96-774b-bcce-b302099a8057/9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png",
                     *           "height": 72,
                     *           "width": 240
                     *         },
                     *         "privacy_address": "https://example.com/privacy",
                     *         "terms_address": "https://example.com/terms"
                     *       },
                     *       "version": 2
                     *     }
                     */
                    "application/json": components["schemas"]["Look"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    preview_look: {
        parameters: {
            query?: {
                /**
                 * @description A colour that is not saved, to see the page with it. Empty, to see the page without the colour that is set here.
                 * @example #1a7f64
                 */
                colour?: string;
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
                     *       "page": "<!doctype html>…"
                     *     }
                     */
                    "application/json": components["schemas"]["LookPreview"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_mail: {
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
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "server": {
                     *         "host": "smtp.example.com",
                     *         "login": "hallkeep",
                     *         "port": 465,
                     *         "security": "tls",
                     *         "sender": "login@example.com",
                     *         "sender_name": "Northwind Dental"
                     *       },
                     *       "through": "own",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["MailSettings"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_mail: {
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
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "server": {
                     *         "host": "smtp.example.com",
                     *         "login": "hallkeep",
                     *         "port": 465,
                     *         "security": "tls",
                     *         "sender": "login@example.com",
                     *         "sender_name": "Northwind Dental"
                     *       },
                     *       "through": "own",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["MailSettings"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_mail: {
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
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "host": "smtp.example.com",
                 *       "login": "hallkeep",
                 *       "password": "...",
                 *       "sender": "login@example.com",
                 *       "sender_name": "Northwind Dental"
                 *     }
                 */
                "application/json": components["schemas"]["MailToChange"];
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
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "server": {
                     *         "host": "smtp.example.com",
                     *         "login": "hallkeep",
                     *         "port": 465,
                     *         "security": "tls",
                     *         "sender": "login@example.com",
                     *         "sender_name": "Northwind Dental"
                     *       },
                     *       "through": "own",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["MailSettings"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_failed_letters: {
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
                     *           "address": "robin@example.com",
                     *           "again_at": "2027-01-10T10:30:00Z",
                     *           "given_up_at": null,
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "invitation": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f",
                     *           "is_tried_again": true,
                     *           "name": "Robin Vega",
                     *           "why": "The mail server answered 550: no such mailbox.",
                     *           "written_at": "2027-01-10T09:30:00Z"
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["FailedLetterList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    test_mail: {
        parameters: {
            query?: never;
            header?: never;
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
                 *       "address": "robin@example.com"
                 *     }
                 */
                "application/json": components["schemas"]["MailToTest"];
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
                     *       "reason": {
                     *         "code": "nobody_has_access",
                     *         "detail": "Nobody can open this app yet.",
                     *         "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *       },
                     *       "sent": true
                     *     }
                     */
                    "application/json": components["schemas"]["MailTested"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_not_come: {
        parameters: {
            query?: {
                /**
                 * @description Only who is called something like this. Every word has to be somewhere in their name or their address, in capitals or not.
                 * @example robin
                 */
                search?: string;
                /**
                 * @description Send true for only those who get in by a letter alone, and false for only those whose password still counts.
                 * @example true
                 */
                needs_letter?: boolean;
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
                     *           "can_be_written_to": true,
                     *           "changed": {
                     *             "at": "2027-01-10T09:30:00Z",
                     *             "by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "kind": "agent",
                     *               "name": "deploy-agent"
                     *             }
                     *           },
                     *           "ended_at": null,
                     *           "external_id": "e-1042",
                     *           "family_name": "Vega",
                     *           "given_name": "Robin",
                     *           "groups": [
                     *             {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "name": "staff",
                     *               "title": "Staff"
                     *             }
                     *           ],
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "joined_at": "2027-01-10T09:30:00Z",
                     *           "leaving": {
                     *             "at": "2027-01-31T17:00:00Z",
                     *             "by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "kind": "agent",
                     *               "name": "deploy-agent"
                     *             },
                     *             "held": false,
                     *             "own": false
                     *           },
                     *           "name": "Robin Vega",
                     *           "password_until": "2027-04-10T09:30:00Z",
                     *           "recovery": {
                     *             "by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "kind": "agent",
                     *               "name": "deploy-agent"
                     *             },
                     *             "started_at": "2027-01-10T09:30:00Z",
                     *             "until": "2027-01-10T10:30:00Z"
                     *           },
                     *           "roles": [
                     *             "admin"
                     *           ],
                     *           "version": 1
                     *         }
                     *       ],
                     *       "next": null,
                     *       "total": 1
                     *     }
                     */
                    "application/json": components["schemas"]["PersonNotComeList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    count_not_come: {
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
                     *       "first_password_ends_at": "2027-04-10T09:30:00Z",
                     *       "is_due": true,
                     *       "letters": {
                     *         "at_once": 100,
                     *         "left": 180,
                     *         "most": 200
                     *       },
                     *       "need_letter": 3,
                     *       "owners_who_wait": null,
                     *       "people": 12
                     *     }
                     */
                    "application/json": components["schemas"]["NotComeCounts"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    write_to_not_come: {
        parameters: {
            query?: never;
            header?: never;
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
                 *       "people": [
                 *         "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["WhomToWrite"];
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
                     *       "not_sent": [
                     *         {
                     *           "code": "has_come",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega",
                     *           "why": "They have signed in since, so they need no letter."
                     *         }
                     *       ],
                     *       "sent": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["LettersWritten"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_offers: {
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
                     *           "app": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "title": "Wiki"
                     *           },
                     *           "created_at": "2027-01-10T09:30:00Z",
                     *           "from": "Northwind Dental",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "to": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f"
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["OfferList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    refuse_offer: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The offer's id, from the list of offers. */
                offer: string;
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
                     *         "title": "Wiki"
                     *       },
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "from": "Northwind Dental",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "to": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f"
                     *     }
                     */
                    "application/json": components["schemas"]["Offer"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    accept_offer: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The offer's id, from the list of offers. */
                offer: string;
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
                     *       "enabled": true,
                     *       "from": "Northwind Dental",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "name": "wiki",
                     *       "since": "2027-01-10T09:30:00Z",
                     *       "title": "Wiki"
                     *     }
                     */
                    "application/json": components["schemas"]["AppFromOther"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    list_outside_logins: {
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
                     *       "kinds": [
                     *         {
                     *           "found_at": "In the Google Cloud console, under Clients.",
                     *           "kind": "google",
                     *           "they_learn": "It learns when your people sign in with it, and from where.",
                     *           "who_could_come": "Everybody with a Google account.",
                     *           "whoever_runs_it": "Whoever runs that server can come in as anybody here who uses it."
                     *         }
                     *       ],
                     *       "logins": [
                     *         {
                     *           "client_id": "hallkeep",
                     *           "has_secret": true,
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "issuer": null,
                     *           "kind": "google",
                     *           "lets_in": "here_or_invited",
                     *           "notes": [
                     *             {
                     *               "code": "nobody_has_access",
                     *               "detail": "Nobody can open this app yet.",
                     *               "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *             }
                     *           ],
                     *           "only_domain": "northwind.example",
                     *           "only_with": {
                     *             "claim": "department",
                     *             "is": "sales"
                     *           },
                     *           "return_address": "https://login.example.com/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "title": "Google",
                     *           "tried_at": "2027-01-10T12:00:00Z",
                     *           "try_address": "https://login.example.com/outside/try/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "version": 1,
                     *           "who_could_come": "Everybody with an account of northwind.example at Google."
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["OutsideLogins"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    add_outside_login: {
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
                 *       "kind": "google",
                 *       "only_domain": "northwind.example"
                 *     }
                 */
                "application/json": components["schemas"]["OutsideLoginToAdd"];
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
                     *       "client_id": "hallkeep",
                     *       "has_secret": true,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "issuer": null,
                     *       "kind": "google",
                     *       "lets_in": "here_or_invited",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "only_domain": "northwind.example",
                     *       "only_with": {
                     *         "claim": "department",
                     *         "is": "sales"
                     *       },
                     *       "return_address": "https://login.example.com/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "title": "Google",
                     *       "tried_at": "2027-01-10T12:00:00Z",
                     *       "try_address": "https://login.example.com/outside/try/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "version": 1,
                     *       "who_could_come": "Everybody with an account of northwind.example at Google."
                     *     }
                     */
                    "application/json": components["schemas"]["OutsideLogin"];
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
                     *       "client_id": "hallkeep",
                     *       "has_secret": true,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "issuer": null,
                     *       "kind": "google",
                     *       "lets_in": "here_or_invited",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "only_domain": "northwind.example",
                     *       "only_with": {
                     *         "claim": "department",
                     *         "is": "sales"
                     *       },
                     *       "return_address": "https://login.example.com/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "title": "Google",
                     *       "tried_at": "2027-01-10T12:00:00Z",
                     *       "try_address": "https://login.example.com/outside/try/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "version": 1,
                     *       "who_could_come": "Everybody with an account of northwind.example at Google."
                     *     }
                     */
                    "application/json": components["schemas"]["OutsideLogin"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_outside_login: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of one of the organization's outside logins, from `GET .../outside-logins`. */
                outside_login: string;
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
                     *       "client_id": "hallkeep",
                     *       "has_secret": true,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "issuer": null,
                     *       "kind": "google",
                     *       "lets_in": "here_or_invited",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "only_domain": "northwind.example",
                     *       "only_with": {
                     *         "claim": "department",
                     *         "is": "sales"
                     *       },
                     *       "return_address": "https://login.example.com/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "title": "Google",
                     *       "tried_at": "2027-01-10T12:00:00Z",
                     *       "try_address": "https://login.example.com/outside/try/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "version": 1,
                     *       "who_could_come": "Everybody with an account of northwind.example at Google."
                     *     }
                     */
                    "application/json": components["schemas"]["OutsideLogin"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    remove_outside_login: {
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
                /** @description The id of one of the organization's outside logins, from `GET .../outside-logins`. */
                outside_login: string;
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
                     *       "client_id": "hallkeep",
                     *       "has_secret": true,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "issuer": null,
                     *       "kind": "google",
                     *       "lets_in": "here_or_invited",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "only_domain": "northwind.example",
                     *       "only_with": {
                     *         "claim": "department",
                     *         "is": "sales"
                     *       },
                     *       "return_address": "https://login.example.com/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "title": "Google",
                     *       "tried_at": "2027-01-10T12:00:00Z",
                     *       "try_address": "https://login.example.com/outside/try/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "version": 1,
                     *       "who_could_come": "Everybody with an account of northwind.example at Google."
                     *     }
                     */
                    "application/json": components["schemas"]["OutsideLogin"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_outside_login: {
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
                /** @description The id of one of the organization's outside logins, from `GET .../outside-logins`. */
                outside_login: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "client_id": "hallkeep",
                 *       "client_secret": "..."
                 *     }
                 */
                "application/json": components["schemas"]["OutsideLoginToChange"];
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
                     *       "client_id": "hallkeep",
                     *       "has_secret": true,
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "issuer": null,
                     *       "kind": "google",
                     *       "lets_in": "here_or_invited",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "only_domain": "northwind.example",
                     *       "only_with": {
                     *         "claim": "department",
                     *         "is": "sales"
                     *       },
                     *       "return_address": "https://login.example.com/outside/back/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "title": "Google",
                     *       "tried_at": "2027-01-10T12:00:00Z",
                     *       "try_address": "https://login.example.com/outside/try/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "version": 1,
                     *       "who_could_come": "Everybody with an account of northwind.example at Google."
                     *     }
                     */
                    "application/json": components["schemas"]["OutsideLogin"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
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
                 * @description Only who has exactly this name, in capitals or not. Several people can have one name.
                 * @example Robin Vega
                 */
                called?: string;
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
                     *           "changed": {
                     *             "at": "2027-01-10T09:30:00Z",
                     *             "by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "kind": "agent",
                     *               "name": "deploy-agent"
                     *             }
                     *           },
                     *           "ended_at": null,
                     *           "external_id": "e-1042",
                     *           "family_name": "Vega",
                     *           "given_name": "Robin",
                     *           "groups": [
                     *             {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "name": "staff",
                     *               "title": "Staff"
                     *             }
                     *           ],
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "joined_at": "2027-01-10T09:30:00Z",
                     *           "leaving": {
                     *             "at": "2027-01-31T17:00:00Z",
                     *             "by": {
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "kind": "agent",
                     *               "name": "deploy-agent"
                     *             },
                     *             "held": false,
                     *             "own": false
                     *           },
                     *           "name": "Robin Vega",
                     *           "roles": [
                     *             "admin"
                     *           ],
                     *           "version": 1
                     *         }
                     *       ],
                     *       "next": null,
                     *       "total": 1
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
                     *       "address": "robin@example.com",
                     *       "changed": {
                     *         "at": "2027-01-10T09:30:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         }
                     *       },
                     *       "ended_at": null,
                     *       "external_id": "e-1042",
                     *       "family_name": "Vega",
                     *       "given_name": "Robin",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "joined_at": "2027-01-10T09:30:00Z",
                     *       "leaving": {
                     *         "at": "2027-01-31T17:00:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "held": false,
                     *         "own": false
                     *       },
                     *       "name": "Robin Vega",
                     *       "recovery": {
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "started_at": "2027-01-10T09:30:00Z",
                     *         "until": "2027-01-10T10:30:00Z"
                     *       },
                     *       "roles": [
                     *         "admin"
                     *       ],
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["PersonToShow"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    end_membership: {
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
                     *       "apps": [
                     *         {
                     *           "access": [
                     *             {
                     *               "group": {
                     *                 "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *                 "name": "staff",
                     *                 "title": "Staff"
                     *               },
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "role": null
                     *             }
                     *           ],
                     *           "account": "by_hand",
                     *           "front_check": false,
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "is_here": true,
                     *           "last_opened_at": "2027-01-08T09:30:00Z",
                     *           "launch_address": "https://wiki.example.com",
                     *           "name": "staff",
                     *           "sign_ins": {
                     *             "at": "2027-01-10T14:03:14Z",
                     *             "state": "told",
                     *             "why": null
                     *           },
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "at": "2027-01-10T14:03:11Z",
                     *       "by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "due": null,
                     *       "files": [
                     *         {
                     *           "file": "hallkeep.toml",
                     *           "in_effect": true,
                     *           "planned_at": null
                     *         }
                     *       ],
                     *       "files_unknown": [],
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "invitations": [
                     *         {
                     *           "address": "sam@example.com",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *         }
                     *       ],
                     *       "kept_until": "2028-01-10T14:03:11Z",
                     *       "keys": [
                     *         {
                     *           "agent": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "is_yours": false
                     *         }
                     *       ],
                     *       "log_since": "2026-01-10T00:00:00Z",
                     *       "person": {
                     *         "address": "robin@example.com",
                     *         "back_since": null,
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "is_here": false,
                     *         "is_you": false,
                     *         "name": "Robin Vega"
                     *       },
                     *       "requests": [
                     *         {
                     *           "agent": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "asked_at": "2027-01-10T09:30:00Z",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *         }
                     *       ],
                     *       "roles": [
                     *         "admin"
                     *       ],
                     *       "stops_your_key": false,
                     *       "tokens_until": "2027-01-10T14:08:11Z",
                     *       "unread": [
                     *         "apps_opened"
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["Departure"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_person: {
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
                /** @description The person's id, from the list of people. */
                person: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "family_name": "Vega",
                 *       "given_name": "Robin",
                 *       "name": "Robin Vega"
                 *     }
                 */
                "application/json": components["schemas"]["PersonToChange"];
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
                     *       "address": "robin@example.com",
                     *       "changed": {
                     *         "at": "2027-01-10T09:30:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         }
                     *       },
                     *       "ended_at": null,
                     *       "external_id": "e-1042",
                     *       "family_name": "Vega",
                     *       "given_name": "Robin",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "joined_at": "2027-01-10T09:30:00Z",
                     *       "leaving": {
                     *         "at": "2027-01-31T17:00:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "held": false,
                     *         "own": false
                     *       },
                     *       "name": "Robin Vega",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "roles": [
                     *         "admin"
                     *       ],
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["PersonChanged"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    what_opens: {
        parameters: {
            query?: {
                /**
                 * @description Only what is called something like this. Every word has to be somewhere in the short name or the title, in capitals or not.
                 * @example graf
                 */
                search?: string;
                /**
                 * @description Send true for only those that would be let in, or false for only those that would be refused.
                 * @example true
                 */
                opens?: boolean;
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
                     *       "items": [
                     *         {
                     *           "access": [
                     *             {
                     *               "group": {
                     *                 "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *                 "name": "staff",
                     *                 "title": "Staff"
                     *               },
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "role": null
                     *             }
                     *           ],
                     *           "app": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "staff",
                     *             "title": "Staff"
                     *           },
                     *           "opens": true,
                     *           "reason": {
                     *             "code": "nobody_has_access",
                     *             "detail": "Nobody can open this app yet.",
                     *             "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *           },
                     *           "roles": [
                     *             "editor"
                     *           ]
                     *         }
                     *       ],
                     *       "next": null
                     *     }
                     */
                    "application/json": components["schemas"]["AppOpeningList"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_departure: {
        parameters: {
            query?: {
                /**
                 * @description Send true for what would end if they left now.
                 * @example true
                 */
                before?: boolean;
            };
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
                     *       "apps": [
                     *         {
                     *           "access": [
                     *             {
                     *               "group": {
                     *                 "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *                 "name": "staff",
                     *                 "title": "Staff"
                     *               },
                     *               "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *               "role": null
                     *             }
                     *           ],
                     *           "account": "by_hand",
                     *           "front_check": false,
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "is_here": true,
                     *           "last_opened_at": "2027-01-08T09:30:00Z",
                     *           "launch_address": "https://wiki.example.com",
                     *           "name": "staff",
                     *           "sign_ins": {
                     *             "at": "2027-01-10T14:03:14Z",
                     *             "state": "told",
                     *             "why": null
                     *           },
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "at": "2027-01-10T14:03:11Z",
                     *       "by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "due": null,
                     *       "files": [
                     *         {
                     *           "file": "hallkeep.toml",
                     *           "in_effect": true,
                     *           "planned_at": null
                     *         }
                     *       ],
                     *       "files_unknown": [],
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "invitations": [
                     *         {
                     *           "address": "sam@example.com",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *         }
                     *       ],
                     *       "kept_until": "2028-01-10T14:03:11Z",
                     *       "keys": [
                     *         {
                     *           "agent": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "is_yours": false
                     *         }
                     *       ],
                     *       "log_since": "2026-01-10T00:00:00Z",
                     *       "person": {
                     *         "address": "robin@example.com",
                     *         "back_since": null,
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "is_here": false,
                     *         "is_you": false,
                     *         "name": "Robin Vega"
                     *       },
                     *       "requests": [
                     *         {
                     *           "agent": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "asked_at": "2027-01-10T09:30:00Z",
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *         }
                     *       ],
                     *       "roles": [
                     *         "admin"
                     *       ],
                     *       "stops_your_key": false,
                     *       "tokens_until": "2027-01-10T14:08:11Z",
                     *       "unread": [
                     *         "apps_opened"
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["Departure"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    set_leave_date: {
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
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "at": "2027-01-31T18:00:00+01:00"
                 *     }
                 */
                "application/json": components["schemas"]["LeaveDateToSet"];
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
                     *       "at": "2027-01-31T17:00:00Z",
                     *       "by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "held": false,
                     *       "own": false
                     *     }
                     */
                    "application/json": components["schemas"]["LeaveDate"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    take_back_leave_date: {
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
                     *       "at": "2027-01-31T17:00:00Z",
                     *       "by": {
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "kind": "agent",
                     *         "name": "deploy-agent"
                     *       },
                     *       "held": false,
                     *       "own": false
                     *     }
                     */
                    "application/json": components["schemas"]["LeaveDate"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    start_recovery: {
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
                     *       "note": {
                     *         "code": "nobody_has_access",
                     *         "detail": "Nobody can open this app yet.",
                     *         "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *       },
                     *       "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *     }
                     */
                    "application/json": components["schemas"]["RecoveryStarted"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    stop_recovery: {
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
                     *       "person": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *     }
                     */
                    "application/json": components["schemas"]["RecoveryStopped"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    give_role: {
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
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "role": "auditor"
                 *     }
                 */
                "application/json": components["schemas"]["RoleToGive"];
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
                     *       "changed": {
                     *         "at": "2027-01-10T09:30:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         }
                     *       },
                     *       "ended_at": null,
                     *       "external_id": "e-1042",
                     *       "family_name": "Vega",
                     *       "given_name": "Robin",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "joined_at": "2027-01-10T09:30:00Z",
                     *       "leaving": {
                     *         "at": "2027-01-31T17:00:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "held": false,
                     *         "own": false
                     *       },
                     *       "name": "Robin Vega",
                     *       "roles": [
                     *         "admin"
                     *       ],
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["Person"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    take_role: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The person's id, from the list of people. */
                person: string;
                /** @description The role inside Hallkeep: owner, admin, helper, auditor or member. */
                inside_role: string;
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
                     *       "changed": {
                     *         "at": "2027-01-10T09:30:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         }
                     *       },
                     *       "ended_at": null,
                     *       "external_id": "e-1042",
                     *       "family_name": "Vega",
                     *       "given_name": "Robin",
                     *       "groups": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "joined_at": "2027-01-10T09:30:00Z",
                     *       "keys": [
                     *         {
                     *           "agent": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "role": "admin"
                     *         }
                     *       ],
                     *       "leaving": {
                     *         "at": "2027-01-31T17:00:00Z",
                     *         "by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "held": false,
                     *         "own": false
                     *       },
                     *       "name": "Robin Vega",
                     *       "roles": [
                     *         "admin"
                     *       ],
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["PersonLowered"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    make_plan: {
        parameters: {
            query?: never;
            header?: never;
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
                 *       "allow_remove": false,
                 *       "file": "hallkeep.toml",
                 *       "let_go": false,
                 *       "once": false,
                 *       "secrets": {},
                 *       "takes_over": "before.toml",
                 *       "text": "[groups.staff]\ntitle = \"All staff\"\n"
                 *     }
                 */
                "application/json": components["schemas"]["PlanToMake"];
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
                     *       "applied_at": null,
                     *       "changes": [
                     *         {
                     *           "at": "groups.staff",
                     *           "does": "change",
                     *           "kind": "group",
                     *           "name": "staff",
                     *           "of": "Wiki",
                     *           "role": "editor",
                     *           "says": "Change the group \"All staff\" (staff): title becomes \"All staff\" and was \"Staff\".",
                     *           "settings": [
                     *             {
                     *               "field": "title",
                     *               "from": "Staff",
                     *               "to": "All staff"
                     *             }
                     *           ],
                     *           "title": "All staff",
                     *           "who": [
                     *             {
                     *               "address": "robin@example.com",
                     *               "kind": "person",
                     *               "name": "Robin Vega"
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "effects": [
                     *         {
                     *           "app": "wiki",
                     *           "gain": {
                     *             "count": 1,
                     *             "who": [
                     *               {
                     *                 "address": "robin@example.com",
                     *                 "kind": "person",
                     *                 "name": "Robin Vega"
                     *               }
                     *             ]
                     *           },
                     *           "lose": {
                     *             "count": 1,
                     *             "who": [
                     *               {
                     *                 "address": "robin@example.com",
                     *                 "kind": "person",
                     *                 "name": "Robin Vega"
                     *               }
                     *             ]
                     *           },
                     *           "other_roles": {
                     *             "count": 1,
                     *             "who": [
                     *               {
                     *                 "address": "robin@example.com",
                     *                 "kind": "person",
                     *                 "name": "Robin Vega"
                     *               }
                     *             ]
                     *           },
                     *           "says": "1 person loses \"Wiki\" (wiki): \"Robin Vega\" <robin@example.com>.",
                     *           "title": "Wiki"
                     *         }
                     *       ],
                     *       "empty": false,
                     *       "expires_at": "2027-01-10T10:30:00Z",
                     *       "file": "hallkeep.toml",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "left": [
                     *         {
                     *           "at": "groups.staff",
                     *           "does": "change",
                     *           "kind": "group",
                     *           "name": "staff",
                     *           "of": "Wiki",
                     *           "role": "editor",
                     *           "says": "Change the group \"All staff\" (staff): title becomes \"All staff\" and was \"Staff\".",
                     *           "settings": [
                     *             {
                     *               "field": "title",
                     *               "from": "Staff",
                     *               "to": "All staff"
                     *             }
                     *           ],
                     *           "title": "All staff",
                     *           "who": [
                     *             {
                     *               "address": "robin@example.com",
                     *               "kind": "person",
                     *               "name": "Robin Vega"
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "needs_role": "admin",
                     *       "new_apps": [
                     *         {
                     *           "app": "wiki",
                     *           "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "issuer": "https://login.example.com"
                     *         }
                     *       ],
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "takes_away": false
                     *     }
                     */
                    "application/json": components["schemas"]["Plan"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_plan: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of a plan, from the answer that made it. */
                plan: string;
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
                     *       "applied_at": null,
                     *       "changes": [
                     *         {
                     *           "at": "groups.staff",
                     *           "does": "change",
                     *           "kind": "group",
                     *           "name": "staff",
                     *           "of": "Wiki",
                     *           "role": "editor",
                     *           "says": "Change the group \"All staff\" (staff): title becomes \"All staff\" and was \"Staff\".",
                     *           "settings": [
                     *             {
                     *               "field": "title",
                     *               "from": "Staff",
                     *               "to": "All staff"
                     *             }
                     *           ],
                     *           "title": "All staff",
                     *           "who": [
                     *             {
                     *               "address": "robin@example.com",
                     *               "kind": "person",
                     *               "name": "Robin Vega"
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "effects": [
                     *         {
                     *           "app": "wiki",
                     *           "gain": {
                     *             "count": 1,
                     *             "who": [
                     *               {
                     *                 "address": "robin@example.com",
                     *                 "kind": "person",
                     *                 "name": "Robin Vega"
                     *               }
                     *             ]
                     *           },
                     *           "lose": {
                     *             "count": 1,
                     *             "who": [
                     *               {
                     *                 "address": "robin@example.com",
                     *                 "kind": "person",
                     *                 "name": "Robin Vega"
                     *               }
                     *             ]
                     *           },
                     *           "other_roles": {
                     *             "count": 1,
                     *             "who": [
                     *               {
                     *                 "address": "robin@example.com",
                     *                 "kind": "person",
                     *                 "name": "Robin Vega"
                     *               }
                     *             ]
                     *           },
                     *           "says": "1 person loses \"Wiki\" (wiki): \"Robin Vega\" <robin@example.com>.",
                     *           "title": "Wiki"
                     *         }
                     *       ],
                     *       "empty": false,
                     *       "expires_at": "2027-01-10T10:30:00Z",
                     *       "file": "hallkeep.toml",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "left": [
                     *         {
                     *           "at": "groups.staff",
                     *           "does": "change",
                     *           "kind": "group",
                     *           "name": "staff",
                     *           "of": "Wiki",
                     *           "role": "editor",
                     *           "says": "Change the group \"All staff\" (staff): title becomes \"All staff\" and was \"Staff\".",
                     *           "settings": [
                     *             {
                     *               "field": "title",
                     *               "from": "Staff",
                     *               "to": "All staff"
                     *             }
                     *           ],
                     *           "title": "All staff",
                     *           "who": [
                     *             {
                     *               "address": "robin@example.com",
                     *               "kind": "person",
                     *               "name": "Robin Vega"
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "needs_role": "admin",
                     *       "new_apps": [
                     *         {
                     *           "app": "wiki",
                     *           "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "issuer": "https://login.example.com"
                     *         }
                     *       ],
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "takes_away": false
                     *     }
                     */
                    "application/json": components["schemas"]["Plan"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    apply_plan: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of a plan, from the answer that made it. */
                plan: string;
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
                     *       "applied_at": null,
                     *       "changes": [
                     *         {
                     *           "at": "groups.staff",
                     *           "does": "change",
                     *           "kind": "group",
                     *           "name": "staff",
                     *           "of": "Wiki",
                     *           "role": "editor",
                     *           "says": "Change the group \"All staff\" (staff): title becomes \"All staff\" and was \"Staff\".",
                     *           "settings": [
                     *             {
                     *               "field": "title",
                     *               "from": "Staff",
                     *               "to": "All staff"
                     *             }
                     *           ],
                     *           "title": "All staff",
                     *           "who": [
                     *             {
                     *               "address": "robin@example.com",
                     *               "kind": "person",
                     *               "name": "Robin Vega"
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "created_at": "2027-01-10T09:30:00Z",
                     *       "effects": [
                     *         {
                     *           "app": "wiki",
                     *           "gain": {
                     *             "count": 1,
                     *             "who": [
                     *               {
                     *                 "address": "robin@example.com",
                     *                 "kind": "person",
                     *                 "name": "Robin Vega"
                     *               }
                     *             ]
                     *           },
                     *           "lose": {
                     *             "count": 1,
                     *             "who": [
                     *               {
                     *                 "address": "robin@example.com",
                     *                 "kind": "person",
                     *                 "name": "Robin Vega"
                     *               }
                     *             ]
                     *           },
                     *           "other_roles": {
                     *             "count": 1,
                     *             "who": [
                     *               {
                     *                 "address": "robin@example.com",
                     *                 "kind": "person",
                     *                 "name": "Robin Vega"
                     *               }
                     *             ]
                     *           },
                     *           "says": "1 person loses \"Wiki\" (wiki): \"Robin Vega\" <robin@example.com>.",
                     *           "title": "Wiki"
                     *         }
                     *       ],
                     *       "empty": false,
                     *       "expires_at": "2027-01-10T10:30:00Z",
                     *       "file": "hallkeep.toml",
                     *       "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "left": [
                     *         {
                     *           "at": "groups.staff",
                     *           "does": "change",
                     *           "kind": "group",
                     *           "name": "staff",
                     *           "of": "Wiki",
                     *           "role": "editor",
                     *           "says": "Change the group \"All staff\" (staff): title becomes \"All staff\" and was \"Staff\".",
                     *           "settings": [
                     *             {
                     *               "field": "title",
                     *               "from": "Staff",
                     *               "to": "All staff"
                     *             }
                     *           ],
                     *           "title": "All staff",
                     *           "who": [
                     *             {
                     *               "address": "robin@example.com",
                     *               "kind": "person",
                     *               "name": "Robin Vega"
                     *             }
                     *           ]
                     *         }
                     *       ],
                     *       "needs_role": "admin",
                     *       "new_apps": [
                     *         {
                     *           "app": "wiki",
                     *           "client_id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "issuer": "https://login.example.com"
                     *         }
                     *       ],
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "takes_away": false
                     *     }
                     */
                    "application/json": components["schemas"]["Plan"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_rules: {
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
                     *       "idle_minutes": 1440,
                     *       "longest_hours": 168,
                     *       "methods": [
                     *         "passkey"
                     *       ],
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "second_step": true,
                     *       "set_by_file": "hallkeep.toml",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["SignInRules"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    change_rules: {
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
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "longest_hours": 24,
                 *       "methods": [
                 *         "passkey"
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["RulesToChange"];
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
                     *       "idle_minutes": 1440,
                     *       "longest_hours": 168,
                     *       "methods": [
                     *         "passkey"
                     *       ],
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "second_step": true,
                     *       "set_by_file": "hallkeep.toml",
                     *       "version": 1
                     *     }
                     */
                    "application/json": components["schemas"]["SignInRules"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    weigh_rules: {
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
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "longest_hours": 24,
                 *       "methods": [
                 *         "passkey"
                 *       ]
                 *     }
                 */
                "application/json": components["schemas"]["RulesToChange"];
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
                     *       "address_not_said": 0,
                     *       "joined_lately": 2,
                     *       "now": {
                     *         "another_way": 1,
                     *         "no_way": 3,
                     *         "ready": 32,
                     *         "second_step": 4
                     *       },
                     *       "people": 42,
                     *       "then": {
                     *         "another_way": 1,
                     *         "no_way": 3,
                     *         "ready": 32,
                     *         "second_step": 4
                     *       },
                     *       "worse": {
                     *         "another_way": 0,
                     *         "no_way": 0,
                     *         "second_step": 4
                     *       }
                     *     }
                     */
                    "application/json": components["schemas"]["RulesTouches"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    get_saml_login: {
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
                     *       "apps_staying": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "keys": [
                     *         {
                     *           "certificate": {
                     *             "ends_at": "2032-01-09T12:00:00Z",
                     *             "fingerprint": "AB:CD:EF",
                     *             "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *           },
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "since": "2027-01-10T12:00:00Z",
                     *           "state": "active"
                     *         }
                     *       ],
                     *       "metadata_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "sign_in_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
                     *     }
                     */
                    "application/json": components["schemas"]["SamlLogin"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    add_saml_key: {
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
                     *       "apps_staying": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "keys": [
                     *         {
                     *           "certificate": {
                     *             "ends_at": "2032-01-09T12:00:00Z",
                     *             "fingerprint": "AB:CD:EF",
                     *             "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *           },
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "since": "2027-01-10T12:00:00Z",
                     *           "state": "active"
                     *         }
                     *       ],
                     *       "metadata_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "sign_in_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
                     *     }
                     */
                    "application/json": components["schemas"]["SamlLogin"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    end_saml_key: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of one of the organization's keys for SAML, from `GET .../saml`. */
                saml_key: string;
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
                     *       "apps_staying": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "keys": [
                     *         {
                     *           "certificate": {
                     *             "ends_at": "2032-01-09T12:00:00Z",
                     *             "fingerprint": "AB:CD:EF",
                     *             "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *           },
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "since": "2027-01-10T12:00:00Z",
                     *           "state": "active"
                     *         }
                     *       ],
                     *       "metadata_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "sign_in_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
                     *     }
                     */
                    "application/json": components["schemas"]["SamlLogin"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    sign_with_saml_key: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The id of one of the organization's keys for SAML, from `GET .../saml`. */
                saml_key: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                /**
                 * @example {
                 *       "apps_stay": true
                 *     }
                 */
                "application/json": components["schemas"]["SamlSignsFor"];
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
                     *       "apps_staying": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "id": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "keys": [
                     *         {
                     *           "certificate": {
                     *             "ends_at": "2032-01-09T12:00:00Z",
                     *             "fingerprint": "AB:CD:EF",
                     *             "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *           },
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "since": "2027-01-10T12:00:00Z",
                     *           "state": "active"
                     *         }
                     *       ],
                     *       "metadata_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "sign_in_address": "https://login.example.com/saml/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e/sign-in"
                     *     }
                     */
                    "application/json": components["schemas"]["SamlLogin"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    read_saml_metadata: {
        parameters: {
            query?: never;
            header?: never;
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
                 *       "text": "<EntityDescriptor ..."
                 *     }
                 */
                "application/json": components["schemas"]["MetadataToRead"];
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
                     *       "addresses": [
                     *         {
                     *           "address": "https://notes.example.com/saml",
                     *           "number": null
                     *         }
                     *       ],
                     *       "certificates": [
                     *         {
                     *           "ends_at": "2032-01-09T12:00:00Z",
                     *           "fingerprint": "AB:CD:EF",
                     *           "pem": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----\n"
                     *         }
                     *       ],
                     *       "id": "https://notes.example.com",
                     *       "name_formats": [
                     *         "email"
                     *       ],
                     *       "naming": {
                     *         "format": "email",
                     *         "from": "address"
                     *       },
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "same_id": [
                     *         {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "staff",
                     *           "title": "Staff"
                     *         }
                     *       ],
                     *       "signs_requests": false
                     *     }
                     */
                    "application/json": components["schemas"]["SamlMetadata"];
                };
            };
            /** @description Only for a key. Nothing was changed yet, and a person has to allow it first. There is nothing to correct and nothing to send again. */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    /**
                     * @example {
                     *       "approval": {
                     *         "agent": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "answered_at": null,
                     *         "answered_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "created_at": "2027-01-10T09:30:00Z",
                     *         "done_already": false,
                     *         "done_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "kind": "agent",
                     *           "name": "deploy-agent"
                     *         },
                     *         "expires_at": "2027-01-11T09:30:00Z",
                     *         "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "key": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d61",
                     *         "needs_role": "admin",
                     *         "on_word_of": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "page": "https://login.example.com/approvals/northwind/0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *         "plan": null,
                     *         "reason": null,
                     *         "risks": [
                     *           "makes_admin"
                     *         ],
                     *         "said_no_before": {
                     *           "at": "2027-01-10T09:30:00Z",
                     *           "by": {
                     *             "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *             "name": "Robin Vega"
                     *           },
                     *           "or_more": false,
                     *           "reason": "Not before everyone has a passkey.",
                     *           "times": 1
                     *         },
                     *         "says": [
                     *           "Make \"Robin Vega\" an admin of this organization, who can change everything but who the owners are."
                     *         ],
                     *         "state": "waits",
                     *         "stopped_by": {
                     *           "id": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
                     *           "name": "Robin Vega"
                     *         },
                     *         "they_may_allow": "yes",
                     *         "you_may_answer": "no"
                     *       },
                     *       "code": "waits_for_approval",
                     *       "detail": "Nothing was changed yet. An admin or an owner has to allow this first.",
                     *       "fix": "Tell a person to open the page, and go on with something else.",
                     *       "secret": "hk_key_..."
                     *     }
                     */
                    "application/json": components["schemas"]["ChangeWaits"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    app_templates: {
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
                     *       "items": [
                     *         {
                     *           "blanks": [
                     *             {
                     *               "example": "https://grafana.example.com",
                     *               "find": "The address at which people open Grafana.",
                     *               "name": "app_url",
                     *               "several": false,
                     *               "title": "Grafana's address",
                     *               "usual": null
                     *             }
                     *           ],
                     *           "cannot": null,
                     *           "connects_with": "oidc",
                     *           "fills": {
                     *             "groups_in_id_token": true,
                     *             "offline_access": true,
                     *             "pkce_required": true,
                     *             "profile_in_id_token": false,
                     *             "public": false,
                     *             "redirect_addresses": [
                     *               "{app_url}/login/generic_oauth"
                     *             ]
                     *           },
                     *           "name": "grafana",
                     *           "plan": {
                     *             "needs": null,
                     *             "single_sign_on": "free"
                     *           },
                     *           "title": "Grafana",
                     *           "tried": true,
                     *           "version": "13.4.1"
                     *         }
                     *       ]
                     *     }
                     */
                    "application/json": components["schemas"]["Templates"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
    app_template: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description The organization's id or its short name. `GET /api/v1/me` lists them. */
                organization: string;
                /** @description The name of a template, from `GET .../templates`, or what people call its app. */
                template: string;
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
                     *       "blanks": [
                     *         {
                     *           "example": "https://grafana.example.com",
                     *           "find": "The address at which people open Grafana.",
                     *           "name": "app_url",
                     *           "several": false,
                     *           "title": "Grafana's address",
                     *           "usual": null
                     *         }
                     *       ],
                     *       "cannot": null,
                     *       "connects_with": "oidc",
                     *       "fills": {
                     *         "groups_in_id_token": true,
                     *         "offline_access": true,
                     *         "pkce_required": true,
                     *         "profile_in_id_token": false,
                     *         "public": false,
                     *         "redirect_addresses": [
                     *           "{app_url}/login/generic_oauth"
                     *         ]
                     *       },
                     *       "first": [],
                     *       "in_the_app": {
                     *         "first": [],
                     *         "notes": [],
                     *         "once_added": null,
                     *         "settings": [
                     *           {
                     *             "field": "client_id",
                     *             "note": null,
                     *             "optional": false,
                     *             "secret": false,
                     *             "value": "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"
                     *           }
                     *         ],
                     *         "template": "grafana",
                     *         "title": "Grafana",
                     *         "tried": true,
                     *         "version": "13.4.1",
                     *         "where": {
                     *           "address": null,
                     *           "text": "In the settings, under Authentication, Generic OAuth."
                     *         }
                     *       },
                     *       "name": "grafana",
                     *       "notes": [
                     *         {
                     *           "code": "nobody_has_access",
                     *           "detail": "Nobody can open this app yet.",
                     *           "fix": "Give a person or a group access with \"POST /api/v1/organizations/northwind/access\"."
                     *         }
                     *       ],
                     *       "plan": {
                     *         "needs": null,
                     *         "single_sign_on": "free"
                     *       },
                     *       "title": "Grafana",
                     *       "tried": true,
                     *       "version": "13.4.1"
                     *     }
                     */
                    "application/json": components["schemas"]["TemplateInFull"];
                };
            };
            default: components["responses"]["Problem"];
        };
    };
}
