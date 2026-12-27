from fastapi import FastAPI
from fastapi.responses import RedirectResponse

app = FastAPI()


@app.get("/logout")
def logout(next: str = "/"):
    response = RedirectResponse(next, status_code=303)
    response.delete_cookie("session")
    return response
