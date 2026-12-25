// Gives pages `navigator.credentials` for passkeys, which the engine does not have. Runs in
// the page's own world, so it keeps nothing secret: it only turns what the page asks into
// plain data for the browser, which checks all of it, and the answer into the objects of
// the standard (WebAuthn, level 3).
(() => {
  if (!isSecureContext || window !== window.top || "PublicKeyCredential" in window) return;
  const ASKED = "browai-passkey-asked", ANSWERED = "browai-passkey-answered";
  const KEY = {}, KIND = "public-key", ES256 = -7;
  const parts = new WeakMap(), waiting = new Map();
  const { parse, stringify } = JSON;
  let turns = 0;

  const encode = (source) => {
    const bytes = ArrayBuffer.isView(source) ? new Uint8Array(source.buffer, source.byteOffset, source.byteLength)
      : new Uint8Array(source);
    return btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  };
  const decode = (text) => Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0)).buffer;
  const refuse = (name, message) => new DOMException(message, name);
  const list = (keys) => (keys || []).filter(({ type }) => type === KIND).map(({ id }) => encode(id));

  function build(Kind, values) {
    const made = new Kind(KEY);
    parts.set(made, values);
    return made;
  }
  function guard(key) {
    if (key !== KEY) throw new TypeError("Illegal constructor");
  }

  class Credential {
    constructor(key) { guard(key); }
    get id() { return parts.get(this).id; }
    get type() { return KIND; }
  }
  class AuthenticatorResponse {
    constructor(key) { guard(key); }
    get clientDataJSON() { return parts.get(this).clientData; }
  }
  class AuthenticatorAttestationResponse extends AuthenticatorResponse {
    get attestationObject() { return parts.get(this).attestation; }
    getAuthenticatorData() { return parts.get(this).data; }
    getPublicKey() { return parts.get(this).publicKey; }
    getPublicKeyAlgorithm() { return ES256; }
    getTransports() { return ["internal"]; }
  }
  class AuthenticatorAssertionResponse extends AuthenticatorResponse {
    get authenticatorData() { return parts.get(this).data; }
    get signature() { return parts.get(this).signature; }
    get userHandle() { return parts.get(this).user; }
  }
  class PublicKeyCredential extends Credential {
    get rawId() { return parts.get(this).rawId; }
    get response() { return parts.get(this).response; }
    get authenticatorAttachment() { return "platform"; }
    getClientExtensionResults() { return { ...parts.get(this).extensions }; }
    toJSON() {
      const { response, id } = this;
      const common = { clientDataJSON: encode(response.clientDataJSON) };
      const own = response instanceof AuthenticatorAttestationResponse
        ? { attestationObject: encode(response.attestationObject), authenticatorData: encode(response.getAuthenticatorData()),
          publicKey: encode(response.getPublicKey()), publicKeyAlgorithm: ES256, transports: response.getTransports() }
        : { authenticatorData: encode(response.authenticatorData), signature: encode(response.signature),
          userHandle: encode(response.userHandle) };
      return { id, rawId: id, type: KIND, authenticatorAttachment: "platform",
        clientExtensionResults: this.getClientExtensionResults(), response: { ...common, ...own } };
    }
    static async isUserVerifyingPlatformAuthenticatorAvailable() { return true; }
    static async isConditionalMediationAvailable() { return false; }
    static async getClientCapabilities() {
      return { conditionalCreate: false, conditionalGet: false, hybridTransport: false, passkeyPlatformAuthenticator: true,
        relatedOrigins: false, signalAllAcceptedCredentials: false, signalCurrentUserDetails: false,
        signalUnknownCredential: false, userVerifyingPlatformAuthenticator: true };
    }
    static parseCreationOptionsFromJSON(options) {
      const keys = (options.excludeCredentials || []).map((key) => ({ ...key, id: decode(key.id) }));
      return { ...options, challenge: decode(options.challenge), excludeCredentials: keys,
        user: { ...options.user, id: decode(options.user.id) } };
    }
    static parseRequestOptionsFromJSON(options) {
      const keys = (options.allowCredentials || []).map((key) => ({ ...key, id: decode(key.id) }));
      return { ...options, challenge: decode(options.challenge), allowCredentials: keys };
    }
  }

  document.addEventListener(ANSWERED, ({ detail }) => {
    const answer = parse(detail), done = waiting.get(answer.turn);
    waiting.delete(answer.turn);
    done?.(answer);
  });

  function ask(wish, signal) {
    const turn = ++turns, tell = (detail) => document.dispatchEvent(new CustomEvent(ASKED, { detail: stringify(detail) }));
    return new Promise((resolve, reject) => {
      const stop = () => { waiting.delete(turn); tell({ turn, cancel: true }); reject(signal.reason); };
      if (signal?.aborted) { reject(signal.reason); return; }
      signal?.addEventListener("abort", stop, { once: true });
      waiting.set(turn, (answer) => {
        signal?.removeEventListener("abort", stop);
        if (answer.error) reject(refuse(answer.error, answer.message));
        else resolve(answer);
      });
      tell({ turn, ...wish });
    });
  }

  function credential(answer, Response, extensions) {
    const fields = ["clientData", "data", "attestation", "publicKey", "signature", "user"].filter((name) => answer[name]);
    const response = build(Response, Object.fromEntries(fields.map((name) => [name, decode(answer[name])])));
    return build(PublicKeyCredential, { id: answer.id, rawId: decode(answer.id), response, extensions });
  }

  class CredentialsContainer {
    constructor(key) { guard(key); }

    async create(options) {
      const wanted = options?.publicKey;
      if (!wanted) throw refuse("NotSupportedError", "Only passkeys can be made here.");
      const { rp, user, challenge, pubKeyCredParams: kinds = [], authenticatorSelection: selection = {} } = wanted;
      if (typeof user?.name !== "string" || typeof rp?.name !== "string") throw new TypeError("rp and user need a name");
      const answer = await ask({ challenge: encode(challenge), site: rp.id, verify: selection.userVerification,
        make: { user: encode(user.id), name: user.name || user.displayName || "", exclude: list(wanted.excludeCredentials),
          algorithms: kinds.filter(({ type }) => type === KIND).map(({ alg }) => alg) } }, options.signal);
      return credential(answer, AuthenticatorAttestationResponse, wanted.extensions?.credProps ? { credProps: { rk: true } } : {});
    }

    async get(options) {
      const wanted = options?.publicKey;
      if (!wanted) return null;
      if (options.mediation === "conditional") throw refuse("NotSupportedError", "Passkeys are not offered in fields here.");
      const answer = await ask({ challenge: encode(wanted.challenge), site: wanted.rpId, verify: wanted.userVerification,
        allow: list(wanted.allowCredentials) }, options.signal);
      return credential(answer, AuthenticatorAssertionResponse, {});
    }

    async store() { throw refuse("NotSupportedError", "Browai saves sign-ins by itself."); }
    async preventSilentAccess() {}
  }

  const kinds = { Credential, PublicKeyCredential, AuthenticatorResponse, AuthenticatorAttestationResponse,
    AuthenticatorAssertionResponse, CredentialsContainer };
  for (const [name, value] of Object.entries(kinds)) {
    Object.defineProperty(value.prototype, Symbol.toStringTag, { value: name, configurable: true });
    Object.defineProperty(window, name, { value, writable: true, configurable: true });
  }
  const container = new CredentialsContainer(KEY);
  Object.defineProperty(Navigator.prototype, "credentials", { get: () => container, enumerable: true, configurable: true });
})();
