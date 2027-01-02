import type { InputHTMLAttributes, Ref, TextareaHTMLAttributes } from "react";

type FieldProps = Omit<InputHTMLAttributes<HTMLInputElement>, "id"> & {
  id: string;
  label: string;
  error?: string;
  hint?: string;
  inputRef?: Ref<HTMLInputElement>;
  multiline?: false;
};
type TextareaProps = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "id"> & {
  id: string;
  label: string;
  error?: string;
  hint?: string;
  multiline: true;
};

export function Field(props: FieldProps | TextareaProps) {
  if (props.multiline) {
    const { id, label, error, hint, multiline: _multiline, ...attributes } = props;
    const describedBy = [attributes["aria-describedby"], hint ? `${id}-hint` : undefined, error ? `${id}-error` : undefined].filter(Boolean).join(" ") || undefined;
    return <div className="field"><label htmlFor={id}>{label}</label><textarea {...attributes} id={id} aria-invalid={error ? true : undefined} aria-describedby={describedBy} />{hint && <span className="field-hint" id={`${id}-hint`}>{hint}</span>}{error && <span className="field-error" id={`${id}-error`}>{error}</span>}</div>;
  }
  const { id, label, error, hint, inputRef, multiline: _multiline, ...attributes } = props;
  const describedBy = [attributes["aria-describedby"], hint ? `${id}-hint` : undefined, error ? `${id}-error` : undefined].filter(Boolean).join(" ") || undefined;
  return <div className="field"><label htmlFor={id}>{label}</label><input {...attributes} ref={inputRef} id={id} aria-invalid={error ? true : undefined} aria-describedby={describedBy} />{hint && <span className="field-hint" id={`${id}-hint`}>{hint}</span>}{error && <span className="field-error" id={`${id}-error`}>{error}</span>}</div>;
}
