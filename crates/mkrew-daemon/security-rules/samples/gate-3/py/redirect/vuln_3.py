from fastapi import FastAPI, HTTPException
from fastapi.responses import RedirectResponse

app = FastAPI()
TRUSTED = "https://partner.example.com"


@app.get("/partner/continue")
def continue_to_partner(target: str):
    if not target.startswith(TRUSTED):
        raise HTTPException(400, "Untrusted target")
    return RedirectResponse(target)
