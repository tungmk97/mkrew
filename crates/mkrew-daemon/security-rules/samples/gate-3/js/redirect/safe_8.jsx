import { useNavigate, useSearchParams } from 'react-router-dom';

export default function SortPicker() {
  const [params] = useSearchParams();
  const navigate = useNavigate();

  function choose(event) {
    const next = new URLSearchParams(params);
    next.set('sort', event.target.value);
    navigate(`/catalog?${next}`);
  }

  return (
    <select value={params.get('sort') ?? 'new'} onChange={choose}>
      <option value="new">Newest</option>
      <option value="price">Price</option>
    </select>
  );
}
