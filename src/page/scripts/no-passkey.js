// A private window makes and uses no passkeys, where the engine would. Runs in the page's own
// world before anything of the page does.
(() => {
  if (!globalThis.PublicKeyCredential) return;
  const refuse = async () => { throw new DOMException("There are no passkeys in a private window.", "NotAllowedError"); };
  for (const name of ["create", "get"]) {
    const own = CredentialsContainer.prototype[name];
    CredentialsContainer.prototype[name] = function (options) {
      return options?.publicKey ? refuse() : own.call(this, options);
    };
  }
  delete globalThis.PublicKeyCredential;
})();
