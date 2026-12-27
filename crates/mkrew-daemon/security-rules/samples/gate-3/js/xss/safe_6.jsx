import { useSearchParams } from 'react-router-dom';

const ICONS = new Map([
  ['success', '<svg viewBox="0 0 16 16"><path d="M2 8l4 4 8-8"/></svg>'],
  ['error', '<svg viewBox="0 0 16 16"><path d="M3 3l10 10M13 3L3 13"/></svg>'],
]);

export default function Toast() {
  const [params] = useSearchParams();
  const icon = ICONS.get(params.get('status')) ?? ICONS.get('success');

  return (
    <div role="status">
      <span dangerouslySetInnerHTML={{ __html: icon }} />
      <span>{params.get('notice')}</span>
    </div>
  );
}
