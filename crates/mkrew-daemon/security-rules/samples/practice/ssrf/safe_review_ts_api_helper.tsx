import { apiFetch } from "@/lib/api";
import { api } from "@/lib/axios";

export default async function UserPage({ params, searchParams }: { params: Promise<{ id: string }>; searchParams: Promise<{ tab?: string }> }) {
  const { id } = await params;
  const { tab = "profile" } = await searchParams;
  const user = await apiFetch(`/users/${id}`);
  const { data } = await api.get(`/users/${id}/${tab}`);
  return <pre>{user.name} {data.length}</pre>;
}
