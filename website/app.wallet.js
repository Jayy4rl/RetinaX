/* ==========================================================================
   RetinaX — Wallet & Soroban Access Control Module
   Split from website/app.js to keep files under 600 lines (issue #636).
   ========================================================================== */
/* ==========================================================================
   Stellar Networks & Freighter Wallet (Issue #283)
   Uses @stellar/freighter-api, loaded in index.html as window.freighterApi.
   ========================================================================== */
const STELLAR_NETWORKS = Object.freeze({
  testnet: Object.freeze({
    labelKey: 'wallet.testnet',
    label: 'Stellar Testnet',
    passphrase: 'Test SDF Network ; September 2015',
  }),
  mainnet: Object.freeze({
    labelKey: 'wallet.mainnet',
    label: 'Stellar Mainnet',
    passphrase: 'Public Global Stellar Network ; September 2015',
  }),
});
const DEFAULT_NETWORK = 'testnet';
const NETWORK_STORAGE_KEY = 'retinax-network';
// How often Freighter is polled for account or network switches (the library default).
const WALLET_WATCH_INTERVAL_MS = 3000;

function isStellarNetwork(network) {
  return Object.prototype.hasOwnProperty.call(STELLAR_NETWORKS, network);
}

function networkLabel(network) {
  const config = STELLAR_NETWORKS[network];
  return i18nText(config.labelKey, config.label);
}

function readStoredNetwork() {
  try {
    const value = window.localStorage && window.localStorage.getItem(NETWORK_STORAGE_KEY);
    return isStellarNetwork(value) ? value : null;
  } catch (_) {
    return null;
  }
}

function writeStoredNetwork(network) {
  try {
    if (window.localStorage) window.localStorage.setItem(NETWORK_STORAGE_KEY, network);
  } catch (_) {
    // The selection still applies to this page view; it just will not be remembered.
  }
}

/** Error raised by wallet operations; `code` identifies the failure for the UI. */
class WalletError extends Error {
  constructor(code, message) {
    super(message);
    this.name = 'WalletError';
    this.code = code;
  }
}

/**
 * Freighter connection state. Listeners passed to subscribe() receive a snapshot after every
 * change, whether it came from this page or from the extension.
 */
const FreighterWallet = {
  address: '',
  walletPassphrase: '',
  network: DEFAULT_NETWORK,
  _watcher: null,
  _listeners: new Set(),

  _api() {
    return typeof window !== 'undefined' ? window.freighterApi : undefined;
  },

  /** Resolves true when the Freighter extension answers; the library gives up after 2 s. */
  async isInstalled() {
    const api = this._api();
    if (!api) return false;
    const result = await api.isConnected();
    return Boolean(result && result.isConnected);
  },

  /** Asks Freighter for access (a popup on first use) and stores the selected account. */
  async connect() {
    if (!(await this.isInstalled())) {
      throw new WalletError('not-installed', 'Freighter is not installed');
    }
    const api = this._api();
    const access = await api.requestAccess();
    if (access.error) throw new WalletError('rejected', access.error.message);
    const details = await api.getNetwork();
    if (details.error) throw new WalletError('network', details.error.message);

    this.address = access.address;
    this.walletPassphrase = details.networkPassphrase;
    this._watch();
    this._emit();
    return this.address;
  },

  /**
   * Ends the session on this page. Freighter has no API to revoke a site's access; users do that
   * in the extension, which the watcher then reports as a disconnection.
   */
  disconnect() {
    if (this._watcher) this._watcher.stop();
    this._watcher = null;
    this.address = '';
    this.walletPassphrase = '';
    this._emit();
  },

  setNetwork(network) {
    if (!isStellarNetwork(network)) throw new TypeError(`Unsupported network: ${network}`);
    this.network = network;
    this._emit();
  },

  /** True when Freighter is set to a different network than the one selected on the page. */
  hasNetworkMismatch() {
    return (
      Boolean(this.address) && this.walletPassphrase !== STELLAR_NETWORKS[this.network].passphrase
    );
  },

  /** Has the connected account sign a transaction for the selected network. */
  async signTransaction(xdr) {
    const api = this._api();
    if (!api || !this.address) throw new WalletError('not-connected', 'Connect Freighter first');
    if (this.hasNetworkMismatch()) {
      throw new WalletError(
        'network-mismatch',
        `Switch Freighter to ${STELLAR_NETWORKS[this.network].label}`
      );
    }
    const result = await api.signTransaction(xdr, {
      networkPassphrase: STELLAR_NETWORKS[this.network].passphrase,
      address: this.address,
    });
    if (result.error) throw new WalletError('rejected', result.error.message);
    return result.signedTxXdr;
  },

  /** Soroban RPC URL configured in Freighter, when it is on the selected network. */
  async sorobanRpcUrl() {
    const api = this._api();
    if (!api || !this.address || this.hasNetworkMismatch()) return '';
    const details = await api.getNetworkDetails();
    return details.error ? '' : details.sorobanRpcUrl || '';
  },

  getState() {
    return {
      address: this.address,
      connected: Boolean(this.address),
      network: this.network,
      networkMismatch: this.hasNetworkMismatch(),
    };
  },

  subscribe(listener) {
    this._listeners.add(listener);
    return () => this._listeners.delete(listener);
  },

  _emit() {
    const state = this.getState();
    this._listeners.forEach((listener) => listener(state));
  },

  // Follows account and network switches made in the extension. An empty address means the
  // wallet was locked or the site's access was revoked.
  _watch() {
    const api = this._api();
    if (this._watcher || !api || typeof api.WatchWalletChanges !== 'function') return;
    this._watcher = new api.WatchWalletChanges(WALLET_WATCH_INTERVAL_MS);
    this._watcher.watch(({ address, networkPassphrase }) => {
      if (!address) {
        this.disconnect();
        return;
      }
      this.address = address;
      this.walletPassphrase = networkPassphrase;
      this._emit();
    });
  },
};

/* ==========================================================================
   Soroban RPC Contract Calls & access_control Client (Issue #284)
   Uses @stellar/stellar-sdk, loaded in index.html as window.StellarSdk. Contract IDs and RPC
   URLs come from window.RETINAX_DEPLOYMENTS, keyed by network.
   ========================================================================== */
// Role and Permission are integer enums in contracts/access_control/src/types.rs, so they are
// passed and returned as u32 values.
const ACCESS_CONTROL_ROLES = Object.freeze([
  'None',
  'Patient',
  'Staff',
  'Optometrist',
  'Ophthalmologist',
  'Admin',
]);
const ACCESS_CONTROL_PERMISSIONS = Object.freeze({
  1: 'ReadAnyRecord',
  2: 'WriteRecord',
  3: 'ManageAccess',
  4: 'ManageUsers',
  5: 'SystemAdmin',
});
// AccessControlError codes, as declared in contracts/access_control/src/types.rs.
const ACCESS_CONTROL_ERRORS = Object.freeze({
  1: 'Unauthorized',
  2: 'InvalidInput',
  3: 'NotFound',
  4: 'DelegationExpired',
  5: 'Paused',
  6: 'AlreadyExists',
  7: 'AlreadyInitialized',
  8: 'DelegationDepthExceeded',
});
const SOROBAN_TX_TIMEOUT_SECONDS = 30;
// pollTransaction waits 1 s between attempts and ledgers close about every 5 s.
const SOROBAN_POLL_ATTEMPTS = 30;

function configuredContractId(network, contractName) {
  const deployments = (typeof window !== 'undefined' && window.RETINAX_DEPLOYMENTS) || {};
  const deployment = deployments[network] || {};
  return (deployment.contracts || {})[contractName] || '';
}

/** Turns a Soroban failure into one readable line, naming access_control error codes. */
function describeAccessControlError(error) {
  const message = String((error && error.message) || error).split('\n')[0];
  const match = /Error\(Contract, #(\d+)\)/.exec(message);
  if (!match) return message;
  const name = ACCESS_CONTROL_ERRORS[match[1]] || 'Unknown';
  return `access_control error ${name} (Error(Contract, #${match[1]}))`;
}

const SorobanClient = {
  _servers: new Map(),

  sdk() {
    const sdk = typeof window !== 'undefined' ? window.StellarSdk : undefined;
    if (!sdk || !sdk.rpc) throw new Error('The Stellar SDK did not load');
    return sdk;
  },

  async _target(network, contractName) {
    const label = STELLAR_NETWORKS[network].label;
    const contractId = configuredContractId(network, contractName);
    if (!contractId) throw new Error(`No ${contractName} contract is configured for ${label}`);
    const deployment = window.RETINAX_DEPLOYMENTS[network];
    const rpcUrl = deployment.rpcUrl || (await FreighterWallet.sorobanRpcUrl());
    if (!rpcUrl) throw new Error(`No Soroban RPC URL is configured for ${label}`);
    return { contractId, rpcUrl, passphrase: STELLAR_NETWORKS[network].passphrase };
  },

  _server(rpcUrl) {
    if (!this._servers.has(rpcUrl)) this._servers.set(rpcUrl, new (this.sdk().rpc.Server)(rpcUrl));
    return this._servers.get(rpcUrl);
  },

  _transaction(account, target, method, args) {
    const sdk = this.sdk();
    return new sdk.TransactionBuilder(account, {
      fee: sdk.BASE_FEE,
      networkPassphrase: target.passphrase,
    })
      .addOperation(new sdk.Contract(target.contractId).call(method, ...args))
      .setTimeout(SOROBAN_TX_TIMEOUT_SECONDS)
      .build();
  },

  /** Simulates a read-only call and returns its decoded value. Nothing is signed or submitted. */
  async read({ network, contract, method, args, source }) {
    const sdk = this.sdk();
    const target = await this._target(network, contract);
    // Simulation never loads the source account, so any valid address works with sequence 0.
    const tx = this._transaction(new sdk.Account(source, '0'), target, method, args);
    const simulation = await this._server(target.rpcUrl).simulateTransaction(tx);
    if (sdk.rpc.Api.isSimulationError(simulation)) throw new Error(simulation.error);
    return { contractId: target.contractId, value: sdk.scValToNative(simulation.result.retval) };
  },

  /**
   * Simulates, signs with the connected `signer`, submits, and waits for a state-changing call
   * to settle.
   */
  async invoke({ network, contract, method, args, signer }) {
    const sdk = this.sdk();
    const target = await this._target(network, contract);
    const server = this._server(target.rpcUrl);

    let account;
    try {
      account = await server.getAccount(signer.address);
    } catch (err) {
      if (!/not found/i.test(err.message)) throw err;
      throw new Error(`${signer.address} has no account on ${STELLAR_NETWORKS[network].label}`);
    }
    // prepareTransaction simulates, then adds the footprint, auth entries and resource fee.
    const prepared = await server.prepareTransaction(
      this._transaction(account, target, method, args)
    );
    const signedXdr = await signer.signTransaction(prepared.toXDR());
    const sent = await server.sendTransaction(
      sdk.TransactionBuilder.fromXDR(signedXdr, target.passphrase)
    );
    if (sent.status !== 'PENDING' && sent.status !== 'DUPLICATE') {
      throw new Error(`The network did not accept the transaction (${sent.status})`);
    }

    const result = await server.pollTransaction(sent.hash, { attempts: SOROBAN_POLL_ATTEMPTS });
    if (result.status !== sdk.rpc.Api.GetTransactionStatus.SUCCESS) {
      const outcome = result.status === 'NOT_FOUND' ? 'was not confirmed in time' : 'failed';
      throw new Error(`Transaction ${sent.hash} ${outcome}`);
    }
    return { contractId: target.contractId, hash: sent.hash, ledger: result.ledger };
  },
};

/** Typed calls to contracts/access_control. */
const AccessControlClient = {
  _account(address) {
    const sdk = SorobanClient.sdk();
    if (!sdk.StrKey.isValidEd25519PublicKey(address)) {
      throw new Error(`Not a valid Stellar account address: ${address || '(empty)'}`);
    }
    return sdk.nativeToScVal(address, { type: 'address' });
  },

  /** get_role(user) -> Role, as its u32 value. */
  async getRole(network, user) {
    const { contractId, value } = await SorobanClient.read({
      network,
      contract: 'access_control',
      method: 'get_role',
      args: [this._account(user)],
      source: user,
    });
    return { contractId, role: Number(value) };
  },

  /** has_permission(user, permission) -> bool. */
  async hasPermission(network, user, permission) {
    const { contractId, value } = await SorobanClient.read({
      network,
      contract: 'access_control',
      method: 'has_permission',
      args: [this._account(user), SorobanClient.sdk().nativeToScVal(permission, { type: 'u32' })],
      source: user,
    });
    return { contractId, granted: Boolean(value) };
  },

  /** assign_role(caller, user, role, expires_at), signed by the connected Freighter account. */
  async assignRole(network, user, role, expiresAt) {
    if (!FreighterWallet.address) {
      throw new WalletError('not-connected', 'Connect Freighter to sign assign_role');
    }
    const sdk = SorobanClient.sdk();
    const args = [
      this._account(FreighterWallet.address),
      this._account(user),
      sdk.nativeToScVal(role, { type: 'u32' }),
      sdk.nativeToScVal(BigInt(expiresAt), { type: 'u64' }),
    ];
    return SorobanClient.invoke({
      network,
      contract: 'access_control',
      method: 'assign_role',
      args,
      signer: FreighterWallet,
    });
  },
};

/* ==========================================================================
   Button Loading State Helper
   ========================================================================== */
function setButtonLoading(
  button,
  loading,
  loadingText = i18nText('common.processing', 'Processing...')
) {
  if (!button) return;

  if (loading) {
    button.classList.add('btn-loading');
    button.dataset.originalText = button.textContent;
    button.innerHTML = `<span class="btn-text">${loadingText}</span>`;
    button.disabled = true;
  } else {
    button.classList.remove('btn-loading');
    if (button.dataset.originalText) {
      button.textContent = button.dataset.originalText;
    }
    button.disabled = false;
  }
}

/* ==========================================================================
   Cross-Contract Status Indicator Helper
   ========================================================================== */
function showCCStatus(containerId, status, message) {
  const container = document.getElementById(containerId);
  if (!container) return;

  const statusClass = `cc-status-${status}`;
  const statusLabel =
    status === 'pending'
      ? i18nText('common.pending', 'PENDING')
      : status === 'success'
        ? i18nText('common.confirmed', 'CONFIRMED')
        : i18nText('common.failed', 'FAILED');

  container.className = `cc-status ${statusClass}`;
  container.innerHTML = `
    <span class="cc-status-label">${statusLabel}</span>
    <span class="cc-status-message">${message}</span>
    ${status === 'pending' ? '<span class="loading-spinner"></span>' : ''}
  `;
  container.style.display = 'flex';
}

function hideCCStatus(containerId) {
  const container = document.getElementById(containerId);
  if (container) {
    container.style.display = 'none';
  }
}

/* ==========================================================================
   Global Loading Spinner
   ========================================================================== */
function initGlobalSpinner() {
  const spinner = document.getElementById('global-spinner');
  if (!spinner) return;

  window.showGlobalSpinner = function (message) {
    if (spinner.show) {
      spinner.show(message || 'Processing...');
    }
  };

  window.hideGlobalSpinner = function () {
    if (spinner.hide) {
      spinner.hide();
    }
  };
}


// Expose for Node/test environments and direct browser globals.
(function exposeWallet(root) {
  const api = {
    STELLAR_NETWORKS,
    DEFAULT_NETWORK,
    NETWORK_STORAGE_KEY,
    WALLET_WATCH_INTERVAL_MS,
    isStellarNetwork,
    networkLabel,
    readStoredNetwork,
    writeStoredNetwork,
    WalletError,
    FreighterWallet,
    ACCESS_CONTROL_ROLES,
    ACCESS_CONTROL_PERMISSIONS,
    ACCESS_CONTROL_ERRORS,
    SOROBAN_TX_TIMEOUT_SECONDS,
    SOROBAN_POLL_ATTEMPTS,
    configuredContractId,
    describeAccessControlError,
    SorobanClient,
    AccessControlClient,
  };
  for (const [k, v] of Object.entries(api)) root[k] = v;
})(typeof window !== 'undefined' ? window : globalThis);
