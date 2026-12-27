import { useNavigate, useSearchParams } from "react-router-dom";

export function Login({ login }: { login: () => Promise<void> }) {
  const [params] = useSearchParams();
  const navigate = useNavigate();
  const submit = async () => {
    await login();
    navigate(params.get("returnTo") ?? "/");
  };
  return <button onClick={submit}>Sign in</button>;
}
