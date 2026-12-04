// The wording of the toasts the package flashes after a change. A toast shows on whichever page the change leads to,
// so an application loads these few texts with every page; the rest of the wording comes with the package's pages.
const en = {
    'mcp.settings.saved': 'MCP settings saved.',
    'mcp.tokens.revoked': 'Token revoked.',
    'mcp.tokens.revoked_all': 'Tokens revoked: :count.',
};

export type ToastKey = keyof typeof en;

const de: Record<ToastKey, string> = {
    'mcp.settings.saved': 'MCP-Einstellungen gespeichert.',
    'mcp.tokens.revoked': 'Token widerrufen.',
    'mcp.tokens.revoked_all': 'Tokens widerrufen: :count.',
};

export const toasts: Record<string, Record<ToastKey, string>> = { en, de };
