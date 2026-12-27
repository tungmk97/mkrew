import { createFileRoute } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import axios from "axios";

const api = axios.create({ baseURL: "/api/files" });

export const Route = createFileRoute("/files/$fileId")({
  component: FileView,
});

function FileView() {
  const { fileId } = Route.useParams();
  const file = useQuery({
    queryKey: ["file", fileId],
    queryFn: async () => (await api.get<string>("/content", { params: { id: fileId } })).data,
  });

  if (file.isPending) return <p>Loading…</p>;
  return <pre>{file.data}</pre>;
}
