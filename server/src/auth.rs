// Signing in: invite codes, passwords, tokens, password resets and
// emailed invitations.

use super::*;

/// A device signed in: (member, role, tag, new token).
pub(crate) type Signed = (u64, Role, u16, Option<String>);

/// How long after POST /workspaces made a workspace an app from before
/// `Saved::seed_key` may set it up with its maker's email alone.
pub(crate) const SEED_GRACE_MS: i64 = 10 * 60_000;

/// What a wrong email or password is told (`check_password`).
pub(crate) const NO_MATCH: &str = "That email and password don't match an account on this server.";

/// Why a hello that signs in no way that works is turned away.
const HAS_WORKSPACE: &str = "This server already has a workspace. Sign in with your email and password, or ask its owner or an admin for an invite code.";

impl Hub {
    /// Check a hello. Ok: (member, role, tag, new token).
    ///
    /// Hashing a password takes a moment (PBKDF2), so it happens outside the
    /// hub's lock: what's needed is read under the lock, hashed without it,
    /// and the result committed under the lock again, after checking that
    /// nothing it relied on changed meanwhile.
    pub(crate) fn sign_in(&self, h: &Hello) -> Result<Signed, String> {
        // a password-reset code from the email POST /auth/forgot sent
        if let Some(code) = given(&h.reset_code) {
            return self.sign_in_with_reset(h, code);
        }
        if let Some(code) = given(&h.invite) {
            return self.sign_in_with_invite(h, code);
        }
        if let Some(code) = given(&h.link_code) {
            return self.sign_in_with_link(h, code);
        }
        // setting up a workspace made with POST /workspaces: the password
        // proves it is its maker (see claim), it signs in to no account here
        if let Some(member) = h
            .claim
            .filter(|_| h.password.is_some() && self.state().canon.is_none())
        {
            return self.claim(h, member);
        }
        if let (Some(email), Some(pw)) = (given(&h.email), h.password.as_deref()) {
            let (g, member) = self.check_password(email, pw)?;
            return self.signed_in(g, &h.device, member, h.tag);
        }
        if let Some(token) = &h.token {
            return self.sign_in_with_token(&h.device, token);
        }
        if let Some(member) = h.claim {
            return self.claim(h, member);
        }
        Err(HAS_WORKSPACE.into())
    }

    /// Signing in with a password-reset code, choosing a new password.
    fn sign_in_with_reset(&self, h: &Hello, code: &str) -> Result<Signed, String> {
        let device = h.device.as_str();
        let email = given(&h.email).ok_or("Type the email you sign in with.")?;
        let pw = h.new_password.as_deref().unwrap_or("");
        // wrong codes are counted apart from wrong passwords: someone
        // locking an email with wrong passwords doesn't stop its owner
        // from resetting it
        let tries = reset_tries(email);
        let _slot = HashSlot::take(&self.hashing)?;
        {
            let mut g = self.state();
            if let Some(why) = g.locked(&tries) {
                return Err(why);
            }
            // a new password that won't do isn't a wrong try
            if let Some(why) = password_problem(pw) {
                return Err(why);
            }
            // a wrong try until the code proves right (as signing in
            // with a password), so many at once can't get past MAX_TRIES
            g.failed(&tries);
        }
        let hashed = Account::new("", pw);
        let mut g = self.state();
        let key = norm_email(email);
        let fresh = g.resets.get(&key).is_some_and(|(c, t)| {
            same(&normalize_code(c), &normalize_code(code)) && now_ms() - t < RESET_MINUTES * 60_000
        });
        let member = g.saved.account_member(email).filter(|_| fresh);
        let Some(member) = member else {
            return Err(format!("That reset code doesn't work. It may be used already or expired (codes last {} minutes). Ask for a new one.", RESET_MINUTES));
        };
        g.resets.remove(&key);
        g.fails.remove(&key);
        g.fails.remove(&tries);
        let kept = g.saved.accounts[&member].email.clone();
        g.saved.accounts.insert(member, hashed.with_email(&kept));
        // a new password: codes made for them earlier no longer sign in
        g.saved.invites.retain(|_, i| i.member != member);
        // and whoever knew the old one (or took a device) is signed out
        let gone = g.saved.sign_out_others(member, device);
        if !gone.is_empty() {
            let _ = self.kicks.send(Arc::new(gone));
        }
        self.signed_in(g, device, member, h.tag)
    }

    /// Signing in with a one-time invite code, maybe choosing a password.
    fn sign_in_with_invite(&self, h: &Hello, code: &str) -> Result<Signed, String> {
        let device = h.device.as_str();
        // a made-up code costs no hashing (checked again below)
        if self.state().saved.find_invite(code).is_none() {
            return Err("That invite code doesn't work. It may be used already or expired (codes last 7 days). Ask for a new one.".into());
        }
        let _slot = match h.new_password {
            Some(_) => Some(HashSlot::take(&self.hashing)?),
            None => None,
        };
        // a password to choose, hashed before the lock (checked below)
        let hashed = h
            .new_password
            .as_deref()
            .filter(|pw| password_problem(pw).is_none())
            .map(|pw| Account::new("", pw));
        let mut g = self.state();
        let Some(key) = g.saved.find_invite(code) else {
            return Err("That invite code doesn't work. It may be used already or expired (codes last 7 days). Ask for a new one.".into());
        };
        let member = g.saved.invites[&key].member;
        // choosing a password: check it all before the code is used up.
        // Someone who already has a password keeps it: a code signs this
        // computer in, it doesn't take over their account (they use their
        // password, or Forgot password, to change it).
        let account = match h.new_password.as_deref() {
            Some(_) if g.saved.accounts.contains_key(&member) => None,
            Some(pw) => {
                let email = given(&h.email)
                    .map(|e| e.trim().to_string())
                    .unwrap_or_else(|| member_field(g.canon.as_deref(), member, "email"));
                if email.is_empty() {
                    return Err("Type your email too: you sign in with it on your other computers and phones.".into());
                }
                if let Some(why) = g.saved.account_problem(member, &email, pw) {
                    return Err(why);
                }
                match hashed {
                    Some(a) => Some(a.with_email(&email)),
                    None => {
                        return Err(password_problem(pw)
                            .unwrap_or_else(|| "Choose another password.".into()))
                    }
                }
            }
            None => None,
        };
        let inv = g.saved.invites.remove(&key).expect("found above");
        if let Some(a) = account {
            g.saved.accounts.insert(member, a);
        }
        if inv.role > g.saved.role_of(member) {
            g.saved.set_role(member, inv.role);
        }
        self.signed_in(g, device, member, h.tag)
    }

    /// A new code that signs another device (a phone) in as `member`, shown
    /// on `device`. An older code this device showed stops working.
    pub(crate) fn new_link(&self, member: u64, device: &str) -> Msg {
        let mut g = self.state();
        let now = now_ms();
        g.links
            .retain(|_, l| now - l.made < LINK_SECS * 1000 && l.device != device);
        if g.links.len() >= MAX_LINKS {
            // the oldest go first
            let mut by_age: Vec<(i64, String)> =
                g.links.iter().map(|(c, l)| (l.made, c.clone())).collect();
            by_age.sort();
            for (_, c) in by_age.into_iter().take(g.links.len() + 1 - MAX_LINKS) {
                g.links.remove(&c);
            }
        }
        let code = loop {
            let c = new_link_code();
            if !g.links.contains_key(&c) {
                break c;
            }
        };
        g.links.insert(
            code.clone(),
            LinkRec {
                member,
                device: device.to_string(),
                made: now,
            },
        );
        Msg::LinkCode {
            code,
            seconds: LINK_SECS as u64,
        }
    }

    /// Signing in with a code another device of the same person showed.
    fn sign_in_with_link(&self, h: &Hello, code: &str) -> Result<Signed, String> {
        const NO_GOOD: &str = "That code doesn't work. It may be used already or expired (codes last 5 minutes). Show a new one on your computer: Work together > Sign in on your phone.";
        let mut g = self.state();
        let now = now_ms();
        let (n, since) = g.link_fails;
        if n >= LINK_TRIES_A_MINUTE && now - since < 60_000 {
            return Err("Too many wrong codes. Wait a minute and try again.".into());
        }
        g.links.retain(|_, l| now - l.made < LINK_SECS * 1000);
        let key = normalize_code(code);
        let found = g.links.get(&key).cloned();
        let Some(link) = found else {
            g.link_fails = if now - since >= 60_000 {
                (1, now)
            } else {
                (n + 1, since)
            };
            return Err(NO_GOOD.into());
        };
        g.links.remove(&key);
        // the computer that showed it was signed out (access removed, the
        // password changed) since: the code goes with it
        if !g
            .saved
            .devices
            .get(&link.device)
            .is_some_and(|d| d.member == link.member)
        {
            return Err(NO_GOOD.into());
        }
        self.signed_in(g, &h.device, link.member, h.tag)
    }

    /// Signing in again with the token an earlier welcome gave this device.
    fn sign_in_with_token(&self, device: &str, token: &str) -> Result<Signed, String> {
        let g = self.state();
        match g.saved.device_with(device, token) {
            Some(d) => Ok((d.member, g.saved.role_of(d.member), d.tag, None)),
            _ => Err("This computer isn't signed in to this server anymore. Sign in with your email and password, or ask the owner or an admin for a new invite code.".into()),
        }
    }

    /// Setting up an empty server: `member` of the workspace the app brings
    /// becomes its owner.
    ///
    /// A workspace made with POST /workspaces (`Saved::seed`) is for the
    /// person who made it: the hello has their email, and as its password
    /// the key POST /workspaces gave their app (`Saved::seed_key`) or their
    /// account's password. Apps from before the key send neither; they set
    /// the workspace up right after making it, so they are let in for
    /// SEED_GRACE_MS after it was made.
    fn claim(&self, h: &Hello, member: u64) -> Result<Signed, String> {
        let device = h.device.as_str();
        let email = given(&h.email).unwrap_or("");
        let proof = h.password.as_deref().filter(|p| !p.is_empty());
        let (seed, key) = {
            let g = self.state();
            (g.saved.seed.clone(), g.saved.seed_key.clone())
        };
        let by_key = match (&key, proof) {
            (Some(k), Some(p)) => same(&k.hash, &hash_token(p)),
            _ => false,
        };
        // the password is hashed outside the lock, counted as a wrong try
        // until it proves right (as signing in)
        let check_password = seed.is_some() && proof.is_some() && !by_key;
        let _slot = if h.new_password.is_some() || check_password {
            Some(HashSlot::take(&self.hashing)?)
        } else {
            None
        };
        if check_password {
            let mut g = self.state();
            if let Some(why) = g.locked(email) {
                return Err(why);
            }
            g.failed(email);
        }
        let by_password =
            check_password && seed.as_ref().zip(proof).is_some_and(|(s, p)| s.check(p));
        let hashed = h
            .new_password
            .as_deref()
            .filter(|pw| password_problem(pw).is_none())
            .map(|pw| Account::new("", pw));
        let mut g = self.state();
        if by_password {
            g.fails.remove(&norm_email(email));
        }
        // a server that once had a workspace (its revision moved past 0)
        // but lost workspace.json is never up for grabs: its owner brings
        // the workspace back with `workboard-server restore`.
        if g.canon.is_none() && g.saved.rev > 0 {
            return Err("This server lost its workspace file. Ask its owner to restore a backup on the server (workboard-server restore).".into());
        }
        // its maker, proven before anything below signs a claim out
        if g.canon.is_none() {
            if let Some(s) = g.saved.seed.clone() {
                if !same(&norm_email(email), &norm_email(&s.email)) {
                    return Err("This workspace is being set up by someone else.".into());
                }
                // (what was checked is still what the workspace keeps)
                let unchanged = seed.as_ref() == Some(&s) && g.saved.seed_key == key;
                let fresh = g
                    .saved
                    .seed_key
                    .as_ref()
                    .is_some_and(|k| now_ms() - k.made < SEED_GRACE_MS);
                let proven = unchanged && (by_key || by_password);
                if !proven {
                    if proof.is_some() {
                        return Err(
                            "That email and password don't match an account on this server.".into(),
                        );
                    }
                    if !fresh {
                        return Err("Update Workboard, then make the workspace again.".into());
                    }
                }
            }
        }
        // only the very first claim wins: two people setting up the same
        // empty server at once must not end up with their workspaces merged.
        // A claim that never brought its workspace (the app quit right
        // after) can be made again from the same computer, and gives way
        // to anyone after claim_wait.
        if g.canon.is_none() && !g.saved.devices.is_empty() {
            let same_device = g.saved.devices.len() == 1 && g.saved.devices.contains_key(device);
            let stale = g
                .saved
                .devices
                .values()
                .all(|d| now_ms() - d.created >= self.claim_wait.as_millis() as i64);
            if !same_device && !stale {
                return Err("Someone else is setting up this server right now. Ask them for an invite code.".into());
            }
            let gone: Vec<String> = g
                .saved
                .devices
                .keys()
                .filter(|d| d.as_str() != device)
                .cloned()
                .collect();
            g.saved.devices.clear();
            g.saved.roles.clear();
            g.saved.invites.clear();
            g.saved.accounts.clear();
            if !gone.is_empty() {
                let _ = self.kicks.send(Arc::new(gone));
            }
        }
        if g.canon.is_none() && g.saved.devices.is_empty() {
            // a workspace made with POST /workspaces: its maker signs in to
            // it with the account they already have on this server
            // (registry.rs). The seed stays until the workspace comes
            // (notify.rs), so a claim that never brings it is proven again.
            if let Some(seed) = g.saved.seed.clone() {
                if h.new_password.is_none() {
                    g.saved.accounts.insert(member, seed);
                }
            }
            if let Some(pw) = h.new_password.as_deref() {
                let email = email.trim().to_string();
                if let Some(why) = g.saved.account_problem(member, &email, pw) {
                    return Err(why);
                }
                let Some(a) = hashed else {
                    return Err(
                        password_problem(pw).unwrap_or_else(|| "Choose another password.".into())
                    );
                };
                g.saved.accounts.insert(member, a.with_email(&email));
            }
            g.saved.set_role(member, Role::Owner);
            return self.signed_in(g, device, member, h.tag);
        }
        Err(HAS_WORKSPACE.into())
    }

    /// Take back the wrong try `check_password` counted for `email` here:
    /// it was right for another workspace (see `Registry::signs_in_to`).
    pub(crate) fn forgive_try(&self, email: &str) {
        self.state().unfail(email);
    }

    /// The member whose account `email` and `pw` are, counting a wrong try
    /// (and refusing while the email is locked). The lock is held on return
    /// so the account can't change before it is used.
    pub(crate) fn check_password(
        &self,
        email: &str,
        pw: &str,
    ) -> Result<(std::sync::MutexGuard<'_, Inner>, u64), String> {
        let _slot = HashSlot::take(&self.hashing)?;
        // the try counts as a wrong one until the password proves right,
        // so many tries at once can't get past MAX_TRIES while they hash
        let stored = {
            let mut g = self.state();
            if let Some(why) = g.locked(email) {
                return Err(why);
            }
            g.failed(email);
            g.saved
                .account_member(email)
                .map(|m| (m, g.saved.accounts[&m].clone()))
        };
        let ok = match &stored {
            Some((_, a)) => a.check(pw),
            None => {
                // as slow as a real check, so the answer doesn't tell who has an account
                let _ = Account::new("x@x.x", pw);
                false
            }
        };
        let mut g = self.state();
        // the account may have changed or gone meanwhile
        let member = stored
            .filter(|(m, a)| ok && g.saved.accounts.get(m) == Some(a))
            .map(|(m, _)| m);
        let Some(member) = member else {
            return Err(NO_MATCH.into());
        };
        g.fails.remove(&norm_email(email));
        Ok((g, member))
    }

    /// Give `device` a new token for `member`.
    pub(crate) fn signed_in(
        &self,
        mut g: std::sync::MutexGuard<'_, Inner>,
        device: &str,
        member: u64,
        tag: Option<u16>,
    ) -> Result<Signed, String> {
        // (inner, then online: the order notify takes them in)
        let mut open: std::collections::HashSet<String> =
            self.online.locked().keys().cloned().collect();
        open.extend(self.watching.locked().keys().cloned());
        let (tag, token) = g
            .saved
            .add_device(device, member, tag, &|d| open.contains(d))
            .ok_or("This server has too many computers and phones signed in right now. Try again later.")?;
        g.dirty = true;
        let role = g.saved.role_of(member);
        drop(g);
        let _ = self.access.send(EVERYONE);
        Ok((member, role, tag, Some(token)))
    }

    /// `member` signed in, so they've joined: if their entry still says
    /// invited, everyone's People shows them as a member from now on, and
    /// the team hears it from them (`joins::join_news`): in the default
    /// channels, and in a direct message with each teammate.
    pub(crate) fn joined(self: &Arc<Self>, member: u64) {
        let news = {
            let mut g = self.state();
            // looked at first: most sign-ins change nothing, and the copy is
            // only copied to change it
            if !still_invited(g.canon.as_deref(), member) {
                return;
            }
            if !g
                .canon
                .as_mut()
                .map(Arc::make_mut)
                .is_some_and(|c| mark_joined(c, member))
            {
                return;
            }
            self.broadcast_canon(&mut g, false);
            // owners and admins whose app is quit hear of it (news.rs)
            if let Some(c) = g.canon.as_deref() {
                let saved = &g.saved;
                let manages = |m: u64| matches!(saved.role_of(m), Role::Owner | Role::Admin);
                let notes = news::joined_notes(c, member, &manages);
                self.notify(&g.saved, notes);
            }
            g.canon
                .as_deref()
                .and_then(|c| joins::join_news(c, member, now_ms(), || wb_sync::random_u64() >> 12))
        };
        // as if their app said it: the same checks, and the people told
        // are notified (iPhones too) as for any message
        if let Some(copy) = news {
            self.push_by_server(member, "joined", copy);
        }
    }

    /// `device` is still signed in here as `member`.
    pub(crate) fn device_is(&self, device: &str, member: u64) -> bool {
        let g = self.state();
        g.saved
            .devices
            .get(device)
            .is_some_and(|d| d.member == member)
    }

    /// Set up `member`'s account or change its password. The hashing happens
    /// outside the hub's lock (see sign_in).
    pub(crate) fn set_password(
        &self,
        member: u64,
        device: &str,
        email: &str,
        password: &str,
        old: Option<&str>,
    ) -> Result<Msg, String> {
        let existing = {
            let mut g = self.state();
            // a device whose access was taken back (Revoke deletes the
            // password) can't set up a new one
            if !g
                .saved
                .devices
                .get(device)
                .is_some_and(|d| d.member == member)
            {
                return Err(crate::ws::ACCESS_REMOVED.into());
            }
            let existing = g.saved.accounts.get(&member).cloned();
            if let Some(a) = &existing {
                if let Some(why) = g.locked(&a.email) {
                    return Err(why);
                }
            }
            // a new email or password that won't do isn't a wrong try
            if let Some(why) = g.saved.account_problem(member, email, password) {
                return Err(why);
            }
            if let Some(a) = &existing {
                // a wrong try until the current password proves right
                g.failed(&a.email);
            }
            existing
        };
        if let Some(a) = &existing {
            if !a.check(old.unwrap_or("")) {
                return Err("Your current password isn't right.".into());
            }
        }
        let fresh = Account::new(email, password);
        let mut g = self.state();
        // the current password was right: that try doesn't count
        if let Some(a) = &existing {
            g.unfail(&a.email);
        }
        if g.saved.accounts.get(&member) != existing.as_ref() {
            return Err("Your account changed in the meantime. Try again.".into());
        }
        if let Some(why) = g.saved.account_problem(member, email, password) {
            return Err(why);
        }
        if let Some(a) = &existing {
            g.fails.remove(&norm_email(&a.email));
        }
        g.saved.accounts.insert(member, fresh);
        // a code made for them earlier no longer signs in as them: with a
        // password they sign in with it (or Forgot password)
        g.saved.invites.retain(|_, i| i.member != member);
        // a changed password signs out their other devices: whoever knew the
        // old one (or took a device) is out
        if existing.is_some() {
            let gone = g.saved.sign_out_others(member, device);
            if !gone.is_empty() {
                let _ = self.kicks.send(Arc::new(gone));
            }
        }
        g.dirty = true;
        drop(g);
        let _ = self.access.send(EVERYONE);
        Ok(Msg::Account {
            email: email.trim().to_string(),
        })
    }

    /// Email a password-reset code when `email` has an account (quietly
    /// does nothing otherwise). False when this server can't send email.
    pub(crate) fn forgot(&self, email: &str) -> bool {
        let mail_home = self.setup_home(MAIL_FILE).to_path_buf();
        let Some(cfg) = load_mail(&mail_home) else {
            return false;
        };
        if !email_ok(email) {
            return true;
        }
        let target = {
            let mut g = self.state();
            let key = norm_email(email);
            let now = now_ms();
            // at most one mail a minute per address
            let recent = g.mailed.get(&key).is_some_and(|t| now - t < 60_000);
            match g.saved.account_member(email) {
                Some(m) if !recent => {
                    // a code still good is sent again, not replaced: asking
                    // for mails doesn't cancel the code its owner is typing
                    let code = match g.resets.get(&key) {
                        Some((c, t)) if now - t < RESET_MINUTES * 60_000 => c.clone(),
                        _ => {
                            let c = new_code();
                            g.resets.insert(key.clone(), (c.clone(), now));
                            c
                        }
                    };
                    g.mailed.retain(|_, t| now - *t < 60_000);
                    g.mailed.insert(key, now);
                    Some((g.saved.accounts[&m].email.clone(), code))
                }
                _ => None,
            }
        };
        if let Some((to, code)) = target {
            jobs::run("mail", move || {
                if let Err(e) = mail::send(
                    &mail_home,
                    &cfg,
                    &mail::reset_mail(&to, &code, RESET_MINUTES),
                ) {
                    eprintln!("couldn't email a reset code to {}: {}", to, e);
                }
            });
        }
        true
    }

    /// Email `who`'s new invite code, when mail is set up and they have an
    /// email. (emailed to, why it failed)
    pub(crate) fn email_invite(
        &self,
        from: u64,
        who: u64,
        code: &str,
        connected_to: Option<&str>,
    ) -> (Option<String>, Option<String>) {
        let mail_home = self.setup_home(MAIL_FILE);
        let Some(cfg) = load_mail(mail_home) else {
            return (None, None);
        };
        let (to, workspace, inviter) = {
            let g = self.state();
            let c = g.canon.as_deref();
            (
                member_field(c, who, "email"),
                c.and_then(|c| c.get("workspace"))
                    .and_then(|w| w.as_str())
                    .unwrap_or("")
                    .to_string(),
                shown_name(c, from),
            )
        };
        if !email_ok(&to) {
            return (None, None);
        }
        let server = mail::link_address(&cfg, connected_to)
            .map(|s| format!("{}{}", s.trim().trim_end_matches('/'), self.prefix()));
        let m = mail::invite_mail(
            &to,
            &workspace,
            &inviter,
            code,
            server.as_deref(),
            INVITE_DAYS,
        );
        match mail::send(mail_home, &cfg, &m) {
            Ok(()) => (Some(to), None),
            Err(e) => (None, Some(e)),
        }
    }

    /// The welcome message, what is hidden from `member`, and its
    /// revision. The copy is only taken (not copied) under the lock; the
    /// message is made after.
    pub(crate) fn welcome(
        &self,
        tag: u16,
        member: u64,
        role: Role,
        token: Option<String>,
    ) -> (String, Vec<u64>, u64) {
        let (canon, rev, email, manages) = {
            let g = self.state();
            (
                g.canon.clone(),
                g.saved.rev,
                g.saved.accounts.get(&member).map(|a| a.email.clone()),
                g.saved.role_of(member).manages(),
            )
        };
        let epoch = self.epoch;
        let Some(canon) = canon else {
            return (
                welcome_json(tag, None, rev, member, role, token, email, &[], epoch, None),
                vec![],
                rev,
            );
        };
        let hidden = wb_sync::hidden_from(&canon, member, manages);
        let (copy, gone) = self.snapshot(&canon, rev, &hidden);
        (
            welcome_json(
                tag,
                Some(&*copy),
                rev,
                member,
                role,
                token,
                email,
                &hidden,
                epoch,
                None,
            ),
            gone.to_vec(),
            rev,
        )
    }

    /// The welcome for an app that reconnects with the copy of revision
    /// `since` from this run of the server, whose connection's copies left
    /// out `was_hidden` (`Seen`): no copy, only what changed since, as a
    /// connection that never broke would have had it (`Canon::delta_for`,
    /// over all those revisions at once). None when the server can't say
    /// what changed since (too long ago, a restore came between): the
    /// whole copy then.
    pub(crate) fn catch_up(
        &self,
        tag: u16,
        member: u64,
        role: Role,
        token: Option<String>,
        since: u64,
        was_hidden: &[u64],
    ) -> Option<(String, Vec<u64>, u64)> {
        let (canon, rev, email, manages, changes) = {
            let g = self.state();
            (
                g.canon.clone()?,
                g.saved.rev,
                g.saved.accounts.get(&member).map(|a| a.email.clone()),
                g.saved.role_of(member).manages(),
                // (every revision so far has its changes noted: each takes
                // `order` before letting go of `g`)
                self.order().catchup.since(since, g.saved.rev)?,
            )
        };
        let hidden = wb_sync::hidden_from(&canon, member, manages);
        let gone = left_out(&canon, &hidden);
        let still: std::collections::HashSet<u64> = gone.iter().copied().collect();
        let back: Vec<u64> = was_hidden
            .iter()
            .filter(|i| !still.contains(i))
            .copied()
            .collect();
        let mut part = wb_sync::delta_of(&canon, &changes).unwrap_or_else(|| json!({}));
        wb_sync::hide(&mut part, &hidden);
        wb_sync::include_whole(&mut part, &canon, &back);
        let text = welcome_json(
            tag,
            None,
            rev,
            member,
            role,
            token,
            email,
            &hidden,
            self.epoch,
            Some((since, &part)),
        );
        Some((text, gone, rev))
    }
}
