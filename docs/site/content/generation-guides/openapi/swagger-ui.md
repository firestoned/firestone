+++
title = "Visualizing with Swagger UI"
linkTitle = "Swagger UI"
weight = 4
description = "View a generated spec with Swagger UI."
+++

## Viewing a Spec

Generate the spec, and serve it with the [Swagger UI](https://swagger.io/tools/swagger-ui/) image:

```bash
firestone generate --resources users.yaml \
    --title "Users" --description "Our users" --version 1.0 \
    openapi > openapi.yaml

docker run --rm -p 8080:8080 \
    -e SWAGGER_JSON=/spec/openapi.yaml \
    -v "$PWD:/spec" \
    swaggerapi/swagger-ui
```

Then open `http://localhost:8080`.

## Hosting Swagger UI in Production

For production, you typically want to serve the documentation alongside your API.

1.  **Generate the Spec File:**
    ```bash
    firestone generate ... openapi > openapi.yaml
    ```
2.  **Serve with your Backend:** Most modern frameworks have easy integrations to serve this file via Swagger UI.
    *   **FastAPI:** Automatic (docs are built-in).
    *   **Flask/Django:** use libraries like `flasgger` or `drf-yasg`.
    *   **Static:** Use the [Swagger UI Docker image](https://hub.docker.com/r/swaggerapi/swagger-ui) and mount your `openapi.yaml`.

For advanced customization (theming, plugins, OAuth2 redirect handling), consult the **[Swagger UI Configuration Docs](https://swagger.io/docs/open-source-tools/swagger-ui/usage/configuration/)**.
