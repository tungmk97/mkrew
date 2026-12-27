import { useSearchParams } from "react-router-dom";

export default function Search() {
  const [params] = useSearchParams();
  const q = params.get("q");
  return <h1 title={q}>Results: {q}</h1>;
}
