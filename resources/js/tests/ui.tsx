import { type ReactNode } from 'react';

import { type McpComponents, type McpTableProps, McpUi } from '../ui';

// Plain elements in place of the application's components: the tests check the package's components, not how an
// application draws them...
const components: McpComponents = {
    FormSection: ({ title, description, children }) => (
        <section>
            <h2>{title}</h2>
            {description && <p>{description}</p>}
            {children}
        </section>
    ),
    FormActions: ({ children }) => <div>{children}</div>,
    Button: ({ variant: _variant, size: _size, ...props }) => <button {...props} />,
    Badge: ({ children }) => <span>{children}</span>,
    Field: ({ children }) => <div>{children}</div>,
    FieldContent: ({ children }) => <div>{children}</div>,
    FieldDescription: (props) => <p {...props} />,
    FieldError: ({ children }) => (children ? <p role="alert">{children}</p> : null),
    FieldLabel: (props) => <label {...props} />,
    FieldSet: (props) => <fieldset {...props} />,
    FieldLegend: ({ variant: _variant, children }) => <legend>{children}</legend>,
    Input: (props) => <input {...props} />,
    Label: (props) => <label {...props} />,
    RadioGroup: ({ children }) => <div role="radiogroup">{children}</div>,
    RadioGroupItem: ({ value }) => <input type="radio" value={value} readOnly />,
    Checkbox: ({ onCheckedChange, ...props }) => (
        <input type="checkbox" onChange={(event) => onCheckedChange(event.target.checked)} {...props} />
    ),
    ConfirmDialog: ({ open, title, description, cancel, confirm, ready, processing, onCancel, onConfirm, children }) =>
        open ? (
            <div role="dialog" aria-label={title}>
                <p>{description}</p>
                {children}
                <button type="button" onClick={onCancel}>
                    {cancel}
                </button>
                <button type="button" disabled={!ready || processing} onClick={onConfirm}>
                    {confirm}
                </button>
            </div>
        ) : null,
    PasswordField: ({ id, label, value, onChange, error }) => (
        <div>
            <label htmlFor={id}>{label}</label>
            <input id={id} type="password" value={value} onChange={(event) => onChange(event.target.value)} />
            {error && <p role="alert">{error}</p>}
        </div>
    ),
    CopyButton: ({ label }) => <button type="button">{label}</button>,
    DataTable: <T extends object>({ label, columns, rows, rowKey, empty, filters, actions }: McpTableProps<T>) => (
        <>
            {filters}
            {actions}
            <table aria-label={label}>
                <thead>
                    <tr>
                        {columns.map((column) => (
                            <th key={column.id}>{column.header}</th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {rows.length === 0 ? (
                        <tr>
                            <td>{empty}</td>
                        </tr>
                    ) : (
                        rows.map((row) => (
                            <tr key={rowKey(row)}>
                                {columns.map((column) => (
                                    <td key={column.id}>{column.cell(row)}</td>
                                ))}
                            </tr>
                        ))
                    )}
                </tbody>
            </table>
        </>
    ),
};

export function Ui({ children }: { children: ReactNode }) {
    return <McpUi components={components}>{children}</McpUi>;
}
