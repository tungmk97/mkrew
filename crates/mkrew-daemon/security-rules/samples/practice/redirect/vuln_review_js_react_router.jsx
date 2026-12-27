import { useNavigate, useSearchParams } from "react-router-dom";
import { login } from "./api";

export default function Login() {
  const [params] = useSearchParams();
  const navigate = useNavigate();
  const handle = async () => {
    await login();
    const to = params.get("redirect");
    if (to) window.location.href = to;
    else navigate("/");
  };
  return <button onClick={handle}>Login</button>;
}
