import { router, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { type MessageKey, useTranslation } from '../i18n';
import { useComponents } from '../ui';

type Expiry = 'month' | 'quarter' | 'year' | 'never';

/** An area a token may be limited to, as the application declares it. */
export interface Area {
    name: string;
    label: string;
    preselected: boolean;
    /** Switched off for now, so no new token may reach it. */
    closed: boolean;
}

/** A token as `ListedToken` lists it. */
export interface McpToken {
    name: string;
    areas: Pick<Area, 'name' | 'label'>[];
    read_only: boolean;
    created_at: string;
    last_used_at: string | null;
    expires_at: string | null;
    expired: boolean;
    revoke: string;
}

/** What the page that lets users make tokens hands to `McpTokensSection`. */
export interface McpSection {
    tokens: McpToken[];
    /** The areas the user may give a token. */
    areas: Area[];
    expiries: Expiry[];
    /** Whether MCP is switched on: off, tokens rest and no new one is made. */
    enabled: boolean;
    /** Where the new token is posted. */
    action: string;
}

/** The new token, which the page flashes as `mcp_token` after making it, with a command that connects a client. */
interface Shown {
    name: string;
    plain: string;
    command?: string;
}

const EXPIRY_NAMES: Record<Expiry, MessageKey> = {
    month: 'mcp.tokens.expiries.month',
    quarter: 'mcp.tokens.expiries.quarter',
    year: 'mcp.tokens.expiries.year',
    never: 'mcp.tokens.expiries.never',
};

/** The user's own tokens: the list, making a new one, and the new one shown once. */
export function McpTokensSection({ mcp }: { mcp: McpSection }) {
    const { FormSection, FormActions, Button, FieldDescription, CopyButton } = useComponents();
    const { t } = useTranslation();
    const flashed = (usePage() as { flash?: { mcp_token?: Shown } }).flash?.mcp_token;
    const [creating, setCreating] = useState(false);
    const [seen, setSeen] = useState<McpToken[]>();
    // Shown on the page its creation led to, until its owner says they have it...
    const shown = seen !== mcp.tokens ? flashed : undefined;

    return (
        <FormSection id="mcp" title={t('mcp.tokens.title')} description={t('mcp.tokens.description')}>
            {shown && (
                <div className="grid gap-4">
                    <p className="text-sm font-medium">{t('mcp.tokens.shown_title', { name: shown.name })}</p>
                    <FieldDescription>{t('mcp.tokens.shown_hint')}</FieldDescription>
                    <code className="rounded-md bg-muted p-4 font-mono text-sm break-all">{shown.plain}</code>
                    {shown.command && (
                        <>
                            <FieldDescription>{t('mcp.tokens.command_hint')}</FieldDescription>
                            <code className="rounded-md bg-muted p-4 font-mono text-sm break-all">{shown.command}</code>
                        </>
                    )}
                    <FormActions>
                        {shown.command && <CopyButton text={shown.command} label={t('mcp.tokens.copy_command')} />}
                        <CopyButton text={shown.plain} label={t('mcp.tokens.copy')} />
                        <Button type="button" onClick={() => setSeen(mcp.tokens)}>
                            {t('mcp.tokens.done')}
                        </Button>
                    </FormActions>
                </div>
            )}
            <McpTokenList tokens={mcp.tokens} />
            {mcp.enabled ? (
                <div>
                    <Button type="button" variant="outline" onClick={() => setCreating(true)}>
                        {t('mcp.tokens.new')}
                    </Button>
                </div>
            ) : (
                <FieldDescription>{t('mcp.tokens.switched_off')}</FieldDescription>
            )}
            <CreateDialog mcp={mcp} open={creating} onClose={() => setCreating(false)} />
        </FormSection>
    );
}

/** Tokens with what they reach, each revoked after asking. */
export function McpTokenList({ tokens }: { tokens: McpToken[] }) {
    const { Badge, Button, ConfirmDialog } = useComponents();
    const { t, label, locale } = useTranslation();
    const [revoking, setRevoking] = useState<McpToken | null>(null);
    const [processing, setProcessing] = useState(false);
    const date = (at: string) => new Date(at).toLocaleDateString(locale);

    if (tokens.length === 0) {
        return <p className="text-sm text-muted-foreground">{t('mcp.tokens.empty')}</p>;
    }

    return (
        <>
            <ul className="divide-y rounded-md border">
                {tokens.map((token) => (
                    <li key={token.revoke} className="flex flex-wrap items-center justify-between gap-3 p-4">
                        <div className="grid min-w-0 gap-2">
                            <div className="flex flex-wrap items-center gap-2">
                                <span className="font-medium break-all">{token.name}</span>
                                {token.expired && <Badge variant="destructive">{t('mcp.tokens.expired')}</Badge>}
                                {token.read_only && <Badge variant="secondary">{t('mcp.tokens.read_only')}</Badge>}
                                {token.areas.map((area) => (
                                    <Badge key={area.name} variant="outline">
                                        {label(area.label)}
                                    </Badge>
                                ))}
                            </div>
                            <p className="text-sm text-muted-foreground">
                                {[
                                    t('mcp.tokens.created_at', { date: date(token.created_at) }),
                                    token.last_used_at
                                        ? t('mcp.tokens.last_used', { date: date(token.last_used_at) })
                                        : t('mcp.tokens.never_used'),
                                    token.expires_at
                                        ? t('mcp.tokens.expires', { date: date(token.expires_at) })
                                        : t('mcp.tokens.never_expires'),
                                ].join(' · ')}
                            </p>
                        </div>
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            aria-label={t('mcp.tokens.revoke_label', { name: token.name })}
                            onClick={() => setRevoking(token)}
                        >
                            {t('mcp.tokens.revoke')}
                        </Button>
                    </li>
                ))}
            </ul>
            <ConfirmDialog
                open={revoking !== null}
                title={t('mcp.tokens.revoke_title', { name: revoking?.name ?? '' })}
                description={t('mcp.tokens.revoke_description')}
                cancel={t('mcp.tokens.cancel')}
                confirm={t('mcp.tokens.revoke')}
                destructive
                ready
                processing={processing}
                onCancel={() => setRevoking(null)}
                onConfirm={() =>
                    revoking &&
                    router.delete(revoking.revoke, {
                        preserveScroll: true,
                        onStart: () => setProcessing(true),
                        onFinish: () => {
                            setProcessing(false);
                            setRevoking(null);
                        },
                    })
                }
            />
        </>
    );
}

function CreateDialog({ mcp, open, onClose }: { mcp: McpSection; open: boolean; onClose: () => void }) {
    const {
        ConfirmDialog,
        Field,
        FieldContent,
        FieldDescription,
        FieldError,
        FieldLabel,
        FieldLegend,
        FieldSet,
        Input,
        Label,
        RadioGroup,
        RadioGroupItem,
        Checkbox,
        PasswordField,
    } = useComponents();
    const { t, label } = useTranslation();
    const form = useForm({
        name: '',
        expiry: 'quarter' as Expiry,
        read_only: false,
        areas: mcp.areas.filter(({ preselected, closed }) => preselected && !closed).map(({ name }) => name),
        current_password: '',
    });

    function close() {
        form.reset();
        form.clearErrors();
        onClose();
    }

    function toggle(area: string, checked: boolean) {
        form.setData('areas', checked ? [...form.data.areas, area] : form.data.areas.filter((name) => name !== area));
    }

    return (
        <ConfirmDialog
            open={open}
            title={t('mcp.tokens.create_title')}
            description={t('mcp.tokens.create_description')}
            cancel={t('mcp.tokens.cancel')}
            confirm={t('mcp.tokens.create')}
            ready={form.data.name.trim() !== '' && form.data.current_password !== ''}
            processing={form.processing}
            onCancel={close}
            onConfirm={() =>
                form.post(mcp.action, {
                    preserveScroll: true,
                    onSuccess: close,
                    onError: () => form.reset('current_password'),
                })
            }
        >
            <Field data-invalid={form.errors.name ? true : undefined}>
                <FieldLabel htmlFor="mcp_token_name">{t('mcp.tokens.name')}</FieldLabel>
                <Input
                    id="mcp_token_name"
                    required
                    maxLength={255}
                    value={form.data.name}
                    onChange={(event) => form.setData('name', event.target.value)}
                    aria-invalid={form.errors.name ? true : undefined}
                />
                <FieldDescription>{t('mcp.tokens.name_hint')}</FieldDescription>
                <FieldError>{form.errors.name}</FieldError>
            </Field>
            <FieldSet data-invalid={form.errors.expiry ? true : undefined}>
                <FieldLegend variant="label">{t('mcp.tokens.expiry')}</FieldLegend>
                <RadioGroup
                    value={form.data.expiry}
                    onValueChange={(value) => form.setData('expiry', value as Expiry)}
                    className="flex flex-wrap gap-x-6 gap-y-3"
                >
                    {mcp.expiries.map((expiry) => (
                        <Label key={expiry} className="font-normal">
                            <RadioGroupItem value={expiry} />
                            {t(EXPIRY_NAMES[expiry])}
                        </Label>
                    ))}
                </RadioGroup>
                <FieldError>{form.errors.expiry}</FieldError>
            </FieldSet>
            <FieldSet data-invalid={form.errors.areas ? true : undefined}>
                <FieldLegend variant="label">{t('mcp.tokens.areas')}</FieldLegend>
                <FieldDescription>{t('mcp.tokens.areas_hint')}</FieldDescription>
                {mcp.areas.map((area) => (
                    <Field key={area.name} orientation="horizontal" data-disabled={area.closed || undefined}>
                        <Checkbox
                            id={`mcp_area_${area.name}`}
                            checked={form.data.areas.includes(area.name)}
                            onCheckedChange={(checked) => toggle(area.name, checked === true)}
                            disabled={area.closed}
                            aria-describedby={
                                area.closed || !area.preselected ? `mcp_area_${area.name}_hint` : undefined
                            }
                        />
                        <FieldContent>
                            <FieldLabel htmlFor={`mcp_area_${area.name}`} className="font-normal">
                                {label(area.label)}
                            </FieldLabel>
                            {(area.closed || !area.preselected) && (
                                <FieldDescription id={`mcp_area_${area.name}_hint`}>
                                    {t(area.closed ? 'mcp.tokens.area_closed' : 'mcp.tokens.opt_in_hint')}
                                </FieldDescription>
                            )}
                        </FieldContent>
                    </Field>
                ))}
                <FieldError>{form.errors.areas}</FieldError>
            </FieldSet>
            <Field orientation="horizontal">
                <Checkbox
                    id="mcp_read_only"
                    checked={form.data.read_only}
                    onCheckedChange={(checked) => form.setData('read_only', checked === true)}
                    aria-describedby="mcp_read_only_hint"
                />
                <FieldContent>
                    <FieldLabel htmlFor="mcp_read_only" className="font-normal">
                        {t('mcp.tokens.read_only')}
                    </FieldLabel>
                    <FieldDescription id="mcp_read_only_hint">{t('mcp.tokens.read_only_hint')}</FieldDescription>
                </FieldContent>
            </Field>
            <PasswordField
                id="mcp_token_password"
                label={t('mcp.tokens.password')}
                value={form.data.current_password}
                onChange={(value) => form.setData('current_password', value)}
                error={form.errors.current_password}
            />
        </ConfirmDialog>
    );
}
