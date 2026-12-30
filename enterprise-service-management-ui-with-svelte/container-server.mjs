import { startContainerServer } from "@axa/sveltekit-bff/server";
import { handler } from "./build/handler.js";

startContainerServer(handler);
