import { useParams } from 'react-router-dom';
import { marked } from 'marked';
import { useMemo } from 'react';

export default function NotePreview() {
  const { draft } = useParams();
  const html = useMemo(() => marked.parse(draft ?? ''), [draft]);

  return (
    <section className="preview">
      <h3>Preview</h3>
      <div dangerouslySetInnerHTML={{ __html: html }} />
    </section>
  );
}
