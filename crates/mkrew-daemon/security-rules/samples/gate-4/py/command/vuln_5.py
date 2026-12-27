import subprocess

from fastapi import FastAPI, HTTPException, Request

app = FastAPI()
FORBIDDEN = (";", "&&", "||")


def run_lookup(domain: str) -> str:
    return subprocess.check_output("nslookup " + domain, shell=True, timeout=10).decode()


@app.get("/dns")
def dns_lookup(request: Request):
    domain = request.query_params.get("domain", "localhost")
    if any(token in domain for token in FORBIDDEN):
        raise HTTPException(status_code=400, detail="invalid domain")
    return {"answer": run_lookup(domain)}
