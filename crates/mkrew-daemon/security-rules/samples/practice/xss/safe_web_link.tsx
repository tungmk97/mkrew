"use client";
export default function View() {
  const { id } = useParams();
  return <a href={`/items/${id}`}>Item</a>;
}
