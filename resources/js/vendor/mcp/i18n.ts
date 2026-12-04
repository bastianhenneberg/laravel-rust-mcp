import { usePage } from '@inertiajs/react';

type Translations = { [key: string]: string | Translations };

// The package's own wording. An application overrides any of it under the same key in the
// translations it shares with every page...
const en = {
    'mcp.tokens.title': 'MCP access',
    'mcp.tokens.description':
        'Personal tokens that let an MCP client such as Claude Code work in your name. A token can never do more than you.',
    'mcp.tokens.empty': 'No tokens yet.',
    'mcp.tokens.new': 'New token',
    'mcp.tokens.create_title': 'New MCP token',
    'mcp.tokens.create_description': 'The token is shown exactly once afterwards. Confirm with your password.',
    'mcp.tokens.name': 'Name',
    'mcp.tokens.name_hint': 'How you will recognise it, such as “Claude Code laptop”.',
    'mcp.tokens.expiry': 'Valid for',
    'mcp.tokens.expiries.month': '30 days',
    'mcp.tokens.expiries.quarter': '90 days',
    'mcp.tokens.expiries.year': '1 year',
    'mcp.tokens.expiries.never': 'No expiry',
    'mcp.tokens.read_only': 'Read only',
    'mcp.tokens.read_only_hint': 'The token can’t change anything.',
    'mcp.tokens.areas': 'Areas',
    'mcp.tokens.areas_hint': 'The token reaches only these areas, and only as far as its account may.',
    'mcp.tokens.opt_in_hint': 'Only tick this if the token really needs it.',
    'mcp.tokens.area_closed': 'Switched off for this installation for now.',
    'mcp.tokens.switched_off': 'MCP is switched off for this installation. Your tokens rest until it is back on.',
    'mcp.tokens.password': 'Your password',
    'mcp.tokens.cancel': 'Cancel',
    'mcp.tokens.create': 'Create token',
    'mcp.tokens.shown_title': 'Token “:name”',
    'mcp.tokens.shown_hint': 'Copy it now: it won’t be shown again.',
    'mcp.tokens.copy': 'Copy token',
    'mcp.tokens.command_hint': 'To connect Claude Code, run this in a terminal:',
    'mcp.tokens.copy_command': 'Copy command',
    'mcp.tokens.copied': 'Copied.',
    'mcp.tokens.revoked': 'Token revoked.',
    'mcp.tokens.revoked_all': 'Tokens revoked: :count.',
    'mcp.overview.tokens_title': 'MCP access',
    'mcp.overview.tokens_hint': 'The tokens of every account. “Connected” means used within the last 10 minutes.',
    'mcp.overview.actions_title': 'MCP log',
    'mcp.overview.actions_hint': 'What tokens changed, refused attempts included. Reading isn’t logged.',
    'mcp.overview.holder': 'Account',
    'mcp.overview.status': 'Status',
    'mcp.overview.token': 'Token',
    'mcp.overview.tool': 'Tool',
    'mcp.overview.outcome': 'Outcome',
    'mcp.overview.from': 'From',
    'mcp.overview.to': 'To',
    'mcp.overview.statuses.connected': 'Connected',
    'mcp.overview.statuses.idle': 'Not connected',
    'mcp.overview.statuses.expired': 'Expired',
    'mcp.overview.revoke_all': 'Revoke all tokens of :name',
    'mcp.overview.revoke_all_title': 'Revoke all tokens of :name?',
    'mcp.overview.revoke_all_hint': 'Every client using one of these tokens loses access right away.',
    'mcp.overview.revoke_all_confirm': 'Revoke all',
    'mcp.overview.cancel': 'Cancel',
    'mcp.settings.title': 'MCP',
    'mcp.settings.hint':
        'Whether people may work in this installation through an MCP client such as Claude Code, and how far.',
    'mcp.settings.section': 'Access via MCP',
    'mcp.settings.section_hint':
        'Switched off, the endpoint is gone and no token works. Tokens are kept and work again once it is back on.',
    'mcp.settings.enabled': 'Allow MCP access',
    'mcp.settings.areas': 'Areas',
    'mcp.settings.areas_hint':
        'Per area: fully on, only reading, or off. No token reaches further than its owner may, whatever is set here.',
    'mcp.settings.states.on': 'On',
    'mcp.settings.states.read_only': 'Read only',
    'mcp.settings.states.off': 'Off',
    'mcp.settings.saved': 'MCP settings saved.',
    'mcp.tokens.done': 'Done',
    'mcp.tokens.never_used': 'Never used',
    'mcp.tokens.columns.holder': 'Account',
    'mcp.tokens.columns.name': 'Token',
    'mcp.tokens.columns.last_used': 'Last used',
    'mcp.tokens.columns.created': 'Created',
    'mcp.tokens.columns.expires': 'Valid until',
    'mcp.tokens.columns.revoke': 'Revoke',
    'mcp.tokens.last_client': 'by :client',
    'mcp.tokens.connected': 'connected · :ago',
    'mcp.tokens.never_expires': 'No expiry',
    'mcp.tokens.expired': 'Expired',
    'mcp.tokens.revoke': 'Revoke',
    'mcp.tokens.revoke_label': 'Revoke token “:name”',
    'mcp.tokens.revoke_title': 'Revoke token “:name”?',
    'mcp.tokens.revoke_description': 'Clients using this token lose access right away.',
    'mcp.actions.title': 'My MCP actions',
    'mcp.actions.description':
        'What your tokens changed lately, refused attempts included. Only changes are logged, not reading.',
    'mcp.actions.empty': 'No actions yet.',
    'mcp.actions.columns.created': 'When',
    'mcp.actions.columns.holder': 'Account',
    'mcp.actions.columns.tool': 'Tool',
    'mcp.actions.columns.token': 'Token',
    'mcp.actions.columns.arguments': 'Given',
    'mcp.actions.outcomes.done': 'Done',
    'mcp.actions.outcomes.invalid': 'Invalid input',
    'mcp.actions.outcomes.denied': 'Refused',
    'mcp.actions.outcomes.failed': 'Failed',
    'mcp.actions.via_browser': 'In the browser',
    'mcp.actions.via_browser_by': 'In the browser (:name)',
} as const;

/** A text of the package, such as `mcp.tokens.title`. */
export type MessageKey = keyof typeof en;

const de: Record<MessageKey, string> = {
    'mcp.tokens.title': 'MCP-Zugänge',
    'mcp.tokens.description':
        'Persönliche Tokens, mit denen ein MCP-Client wie Claude Code in deinem Namen arbeitet. Ein Token kann nie mehr als du.',
    'mcp.tokens.empty': 'Noch kein Token.',
    'mcp.tokens.new': 'Neues Token',
    'mcp.tokens.create_title': 'Neues MCP-Token',
    'mcp.tokens.create_description': 'Das Token wird danach genau einmal angezeigt. Bestätige mit deinem Passwort.',
    'mcp.tokens.name': 'Name',
    'mcp.tokens.name_hint': 'Woran du es wiedererkennst, etwa „Claude Code Laptop“.',
    'mcp.tokens.expiry': 'Gültig',
    'mcp.tokens.expiries.month': '30 Tage',
    'mcp.tokens.expiries.quarter': '90 Tage',
    'mcp.tokens.expiries.year': '1 Jahr',
    'mcp.tokens.expiries.never': 'Unbegrenzt',
    'mcp.tokens.read_only': 'Nur lesen',
    'mcp.tokens.read_only_hint': 'Das Token kann nichts ändern.',
    'mcp.tokens.areas': 'Bereiche',
    'mcp.tokens.areas_hint': 'Das Token reicht nur in diese Bereiche, und nur so weit, wie sein Konto darf.',
    'mcp.tokens.opt_in_hint': 'Nur ankreuzen, wenn das Token das wirklich braucht.',
    'mcp.tokens.area_closed': 'Für diese Installation gerade abgeschaltet.',
    'mcp.tokens.switched_off': 'MCP ist für diese Installation abgeschaltet. Deine Tokens ruhen, bis es wieder an ist.',
    'mcp.tokens.password': 'Dein Passwort',
    'mcp.tokens.cancel': 'Abbrechen',
    'mcp.tokens.create': 'Token erstellen',
    'mcp.tokens.shown_title': 'Token „:name“',
    'mcp.tokens.shown_hint': 'Kopiere es jetzt: Es wird nicht noch einmal angezeigt.',
    'mcp.tokens.copy': 'Token kopieren',
    'mcp.tokens.command_hint': 'Um Claude Code zu verbinden, führe das in einem Terminal aus:',
    'mcp.tokens.copy_command': 'Befehl kopieren',
    'mcp.tokens.copied': 'Kopiert.',
    'mcp.tokens.revoked': 'Token widerrufen.',
    'mcp.tokens.revoked_all': 'Tokens widerrufen: :count.',
    'mcp.overview.tokens_title': 'MCP-Zugänge',
    'mcp.overview.tokens_hint': 'Die Tokens aller Konten. „Verbunden“ heißt: in den letzten 10 Minuten benutzt.',
    'mcp.overview.actions_title': 'MCP-Protokoll',
    'mcp.overview.actions_hint':
        'Was Tokens geändert haben, abgelehnte Versuche eingeschlossen. Lesen kommt nicht ins Protokoll.',
    'mcp.overview.holder': 'Konto',
    'mcp.overview.status': 'Status',
    'mcp.overview.token': 'Token',
    'mcp.overview.tool': 'Werkzeug',
    'mcp.overview.outcome': 'Ergebnis',
    'mcp.overview.from': 'Von',
    'mcp.overview.to': 'Bis',
    'mcp.overview.statuses.connected': 'Verbunden',
    'mcp.overview.statuses.idle': 'Nicht verbunden',
    'mcp.overview.statuses.expired': 'Abgelaufen',
    'mcp.overview.revoke_all': 'Alle Tokens von :name widerrufen',
    'mcp.overview.revoke_all_title': 'Alle Tokens von :name widerrufen?',
    'mcp.overview.revoke_all_hint': 'Jeder Client mit einem dieser Tokens verliert sofort den Zugang.',
    'mcp.overview.revoke_all_confirm': 'Alle widerrufen',
    'mcp.overview.cancel': 'Abbrechen',
    'mcp.settings.title': 'MCP',
    'mcp.settings.hint':
        'Ob man in dieser Installation über einen MCP-Client wie Claude Code arbeiten darf, und wie weit.',
    'mcp.settings.section': 'Zugang über MCP',
    'mcp.settings.section_hint':
        'Abgeschaltet ist der Zugang weg und kein Token wirkt. Die Tokens bleiben und wirken wieder, sobald er an ist.',
    'mcp.settings.enabled': 'MCP-Zugang erlauben',
    'mcp.settings.areas': 'Bereiche',
    'mcp.settings.areas_hint':
        'Je Bereich: ganz an, nur lesen oder aus. Kein Token reicht weiter als sein Inhaber, egal was hier steht.',
    'mcp.settings.states.on': 'An',
    'mcp.settings.states.read_only': 'Nur lesen',
    'mcp.settings.states.off': 'Aus',
    'mcp.settings.saved': 'MCP-Einstellungen gespeichert.',
    'mcp.tokens.done': 'Fertig',
    'mcp.tokens.never_used': 'Noch nie benutzt',
    'mcp.tokens.columns.holder': 'Konto',
    'mcp.tokens.columns.name': 'Token',
    'mcp.tokens.columns.last_used': 'Zuletzt benutzt',
    'mcp.tokens.columns.created': 'Erstellt',
    'mcp.tokens.columns.expires': 'Gültig bis',
    'mcp.tokens.columns.revoke': 'Widerrufen',
    'mcp.tokens.last_client': 'von :client',
    'mcp.tokens.connected': 'verbunden · :ago',
    'mcp.tokens.never_expires': 'Unbegrenzt',
    'mcp.tokens.expired': 'Abgelaufen',
    'mcp.tokens.revoke': 'Widerrufen',
    'mcp.tokens.revoke_label': 'Token „:name“ widerrufen',
    'mcp.tokens.revoke_title': 'Token „:name“ widerrufen?',
    'mcp.tokens.revoke_description': 'Clients mit diesem Token verlieren sofort den Zugang.',
    'mcp.actions.title': 'Meine MCP-Aktionen',
    'mcp.actions.description':
        'Was deine Tokens zuletzt geändert haben, abgelehnte Versuche eingeschlossen. Nur Änderungen kommen ins Protokoll, Lesen nicht.',
    'mcp.actions.empty': 'Noch keine Aktionen.',
    'mcp.actions.columns.created': 'Wann',
    'mcp.actions.columns.holder': 'Konto',
    'mcp.actions.columns.tool': 'Werkzeug',
    'mcp.actions.columns.token': 'Token',
    'mcp.actions.columns.arguments': 'Angaben',
    'mcp.actions.outcomes.done': 'Erledigt',
    'mcp.actions.outcomes.invalid': 'Ungültige Eingabe',
    'mcp.actions.outcomes.denied': 'Abgelehnt',
    'mcp.actions.outcomes.failed': 'Fehlgeschlagen',
    'mcp.actions.via_browser': 'Im Browser',
    'mcp.actions.via_browser_by': 'Im Browser (:name)',
};

export const messages: Record<string, Record<MessageKey, string>> = { en, de };

function shared(translations: Translations | undefined, key: string): string | undefined {
    let found: string | Translations | undefined = translations;

    for (const segment of key.split('.')) {
        found = typeof found === 'object' ? found[segment] : undefined;
    }

    return typeof found === 'string' ? found : undefined;
}

export function useTranslation() {
    const { locale, translations } = usePage<{ locale?: string; translations?: Translations }>().props;
    const language = locale?.split('-')[0] ?? 'en';

    return {
        locale: language,
        t: (key: MessageKey, replace: Record<string, string | number> = {}) =>
            Object.entries(replace).reduce(
                (result, [name, value]) => result.replaceAll(`:${name}`, String(value)),
                shared(translations, key) ?? (messages[language] ?? en)[key],
            ),
        // An application declares its areas with a label that is either the text itself or the key of its
        // translation...
        label: (label: string) => shared(translations, label) ?? label,
    };
}
