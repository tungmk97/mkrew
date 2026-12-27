"use client";
export default function View() {
  const { id } = useParams();
  const { data } = useQuery({ queryKey: ['i', id], queryFn: () => fetch(`/api/items/${id}`).then((r) => r.json()) });
  return <p>{data?.name}</p>;
}
