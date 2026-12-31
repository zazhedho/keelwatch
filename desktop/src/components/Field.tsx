import type { InputHTMLAttributes, TextareaHTMLAttributes } from "react";

type FieldProps = Omit<InputHTMLAttributes<HTMLInputElement>, "id"> & {
  id: string;
  label: string;
  error?: string;
  multiline?: false;
};
type TextareaProps = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "id"> & {
  id: string;
  label: string;
  error?: string;
  multiline: true;
};

export function Field(props: FieldProps | TextareaProps) {
  if (props.multiline) {
    const { id, label, error, multiline: _multiline, ...attributes } = props;
    const describedBy = error ? `${id}-error` : undefined;
    return <div className="field"><label htmlFor={id}>{label}</label><textarea {...attributes} id={id} aria-invalid={error ? true : undefined} aria-describedby={describedBy} />{error && <span className="field-error" id={describedBy}>{error}</span>}</div>;
  }
  const { id, label, error, multiline: _multiline, ...attributes } = props;
  const describedBy = error ? `${id}-error` : undefined;
  return <div className="field"><label htmlFor={id}>{label}</label><input {...attributes} id={id} aria-invalid={error ? true : undefined} aria-describedby={describedBy} />{error && <span className="field-error" id={describedBy}>{error}</span>}</div>;
}
