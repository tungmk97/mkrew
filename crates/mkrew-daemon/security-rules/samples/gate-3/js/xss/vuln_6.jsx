import DOMPurify from 'dompurify';
import { useParams, useSearchParams } from 'react-router-dom';
import { useArticle } from '../hooks/useArticle';

export default function Article() {
  const { id } = useParams();
  const [params] = useSearchParams();
  const article = useArticle(id);
  if (!article) return null;

  const body = DOMPurify.sanitize(article.body);
  const heading = params.get('heading') ?? article.title;

  return (
    <article
      dangerouslySetInnerHTML={{ __html: `<h1>${heading}</h1>${body}` }}
    />
  );
}
