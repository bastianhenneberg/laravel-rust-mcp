import { Link, router, setLayoutProps, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { Button } from '@/components/ui/button';

import { type McpToken, McpTokenList } from '../../../vendor/mcp/components/McpTokens';
import { ConfirmDialog, PageHeader } from '../../../vendor/mcp/frame';
import { type MessageKey, useTranslation } from '../../../vendor/mcp/i18n';
import { type McpTableProps } from '../../../vendor/mcp/ui';

type Status = 'connected' | 'idle' | 'expired';

interface TokensProps {
    tokens: McpToken[];
    pages: NonNullable<McpTableProps<McpToken>['pages']>;
    query: { holder: string | null; status: Status | null; sort: string; direction: 'asc' | 'desc' };
    /** Such as `user:5`, by the name the person looking may read. */
    holders: { id: string; name: string }[];
    statuses: Status[];
    /** Where to revoke every token of the holder filtered by, if the person looking may. */
    revoke_all: string | null;
    holder_name: string | null;
    log: string;
}

const STATUS_NAMES: Record<Status, MessageKey> = {
    connected: 'mcp.overview.statuses.connected',
    idle: 'mcp.overview.statuses.idle',
    expired: 'mcp.overview.statuses.expired',
};

export default function Tokens({ tokens, pages, query, holders, statuses, revoke_all, holder_name, log }: TokensProps) {
    const { t } = useTranslation();
    const { url } = usePage();
    const [revoking, setRevoking] = useState(false);
    const [processing, setProcessing] = useState(false);
    const title = t('mcp.overview.tokens_title');

    useEffect(() => {
        setLayoutProps({ breadcrumbs: [{ title, href: url }] });
    }, [title, url]);

    return (
        <>
            <PageHeader
                title={title}
                description={t('mcp.overview.tokens_hint')}
                actions={
                    <Button variant="outline" asChild>
                        <Link href={log}>{t('mcp.overview.actions_title')}</Link>
                    </Button>
                }
            />

            <McpTokenList
                tokens={tokens}
                query={query}
                pages={pages}
                filters={[
                    {
                        kind: 'select',
                        name: 'holder',
                        label: t('mcp.overview.holder'),
                        options: holders.map((holder) => ({ value: holder.id, label: holder.name })),
                    },
                    {
                        kind: 'select',
                        name: 'status',
                        label: t('mcp.overview.status'),
                        options: statuses.map((status) => ({ value: status, label: t(STATUS_NAMES[status]) })),
                    },
                ]}
                actions={
                    revoke_all &&
                    holder_name &&
                    tokens.length > 0 && (
                        <Button variant="outline" className="col-span-2" onClick={() => setRevoking(true)}>
                            {t('mcp.overview.revoke_all', { name: holder_name })}
                        </Button>
                    )
                }
            />

            <ConfirmDialog
                open={revoking}
                title={t('mcp.overview.revoke_all_title', { name: holder_name ?? '' })}
                description={t('mcp.overview.revoke_all_hint')}
                cancel={t('mcp.overview.cancel')}
                confirm={t('mcp.overview.revoke_all_confirm')}
                destructive
                ready
                processing={processing}
                onCancel={() => setRevoking(false)}
                onConfirm={() =>
                    revoke_all &&
                    router.delete(revoke_all, {
                        preserveScroll: true,
                        onStart: () => setProcessing(true),
                        onFinish: () => {
                            setProcessing(false);
                            setRevoking(false);
                        },
                    })
                }
            />
        </>
    );
}
