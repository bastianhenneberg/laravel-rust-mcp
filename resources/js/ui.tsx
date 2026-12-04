import { type ComponentProps, type ComponentType, createContext, type ReactNode, useContext } from 'react';

/** A column of a list: `id` is also the name the server sorts by. */
export interface McpTableColumn<T> {
    id: string;
    header: string;
    cell: (row: T) => ReactNode;
    sortable?: boolean | 'desc-first';
    hideable?: boolean;
    showFrom?: 'sm' | 'md' | 'lg' | '2xl';
    className?: string;
}

/** A list as the application draws all of its lists; with `query` and `pages` the server sorts, filters and pages it. */
export interface McpTableProps<T> {
    id: string;
    label: string;
    columns: McpTableColumn<T>[];
    rows: T[];
    rowKey: (row: T) => string | number;
    empty: string;
    query?: Record<string, string | number | null>;
    pages?: { current: number; last: number; total: number; previous: string | null; next: string | null };
    filters?: ReactNode;
    actions?: ReactNode;
}

/**
 * The application's own components, which the package's components are built from, so they look and behave like
 * the rest of the application. The shapes are shadcn/ui's, plus a few an application has anyway: a section of a
 * settings page, a dialog that asks before a change, a password field, a button that copies a text and the table every
 * list of the application is drawn with.
 */
export interface McpComponents {
    FormSection: ComponentType<{ id?: string; title: string; description?: string; children: ReactNode }>;
    FormActions: ComponentType<{ children: ReactNode }>;
    Button: ComponentType<
        ComponentProps<'button'> & { variant?: 'default' | 'outline' | 'destructive'; size?: 'default' | 'sm' }
    >;
    Badge: ComponentType<{ variant?: 'secondary' | 'outline' | 'destructive'; children: ReactNode }>;
    Field: ComponentType<{
        'data-invalid'?: boolean;
        'data-disabled'?: boolean;
        orientation?: 'horizontal';
        children: ReactNode;
    }>;
    FieldContent: ComponentType<{ children: ReactNode }>;
    FieldDescription: ComponentType<ComponentProps<'p'>>;
    FieldError: ComponentType<{ children?: ReactNode }>;
    FieldLabel: ComponentType<ComponentProps<'label'>>;
    FieldSet: ComponentType<ComponentProps<'fieldset'> & { 'data-invalid'?: boolean }>;
    FieldLegend: ComponentType<{ variant?: 'legend' | 'label'; children: ReactNode }>;
    Input: ComponentType<ComponentProps<'input'>>;
    Label: ComponentType<ComponentProps<'label'>>;
    RadioGroup: ComponentType<{
        value: string;
        onValueChange: (value: string) => void;
        className?: string;
        children: ReactNode;
    }>;
    RadioGroupItem: ComponentType<{ value: string }>;
    Checkbox: ComponentType<{
        id: string;
        checked: boolean;
        onCheckedChange: (checked: boolean | 'indeterminate') => void;
        disabled?: boolean;
        'aria-describedby'?: string;
    }>;
    ConfirmDialog: ComponentType<{
        open: boolean;
        title: string;
        description: string;
        cancel: string;
        confirm: string;
        destructive?: boolean;
        ready: boolean;
        processing: boolean;
        onCancel: () => void;
        onConfirm: () => void;
        children?: ReactNode;
    }>;
    PasswordField: ComponentType<{
        id: string;
        label: string;
        value: string;
        onChange: (value: string) => void;
        error?: string;
    }>;
    CopyButton: ComponentType<{ text: string; label: string }>;
    DataTable: <T extends object>(props: McpTableProps<T>) => ReactNode;
}

const Components = createContext<McpComponents | null>(null);

/** Hands the application's components to every component of the package below it. */
export function McpUi({ components, children }: { components: McpComponents; children: ReactNode }) {
    return <Components.Provider value={components}>{children}</Components.Provider>;
}

export function useComponents(): McpComponents {
    const components = useContext(Components);

    if (!components) {
        throw new Error('laravel-rust-mcp: render its components inside <McpUi components={…}>.');
    }

    return components;
}
