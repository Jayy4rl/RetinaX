/* ==========================================================================
   RetinaX — Simulators & UI Interactions Module
   Split from website/app.js to keep files under 600 lines (issue #636).
   ========================================================================== */
/* ==========================================================================
   GSAP Mega Animation Timelines
   ========================================================================== */
// Retained for future opt-in page transitions; AOS handles the current page.
// eslint-disable-next-line no-unused-vars
function initGSAPAnimations() {
  if (typeof gsap === 'undefined') return;

  // Hero Section Staggered Entrance
  const heroTl = gsap.timeline();

  heroTl
    .from('.hero-tag', {
      opacity: 0,
      y: -20,
      duration: 0.6,
      ease: 'power2.out',
    })
    .from(
      '.hero-title',
      {
        opacity: 0,
        y: 30,
        duration: 0.8,
        ease: 'power3.out',
      },
      '-=0.3'
    )
    .from(
      '.hero-sub',
      {
        opacity: 0,
        y: 20,
        duration: 0.7,
        ease: 'power2.out',
      },
      '-=0.4'
    )
    .from(
      '.hero-cta-group .btn',
      {
        opacity: 0,
        y: 20,
        stagger: 0.15,
        duration: 0.6,
        ease: 'back.out(1.7)',
      },
      '-=0.4'
    )
    .from(
      '.hero-image-wrapper',
      {
        opacity: 0,
        scale: 0.95,
        duration: 0.9,
        ease: 'power3.out',
      },
      '-=0.8'
    );

  // GSAP Hover Micro-Interactions on Contract Cards
  const cards = document.querySelectorAll('.contract-card, .segment-img-card');
  cards.forEach((card) => {
    card.addEventListener('mouseenter', () => {
      gsap.to(card, { y: -6, duration: 0.25, ease: 'power2.out' });
    });
    card.addEventListener('mouseleave', () => {
      gsap.to(card, { y: 0, duration: 0.25, ease: 'power2.out' });
    });
  });
}

/* ==========================================================================
   Tab Switching Logic
   ========================================================================== */
function initDemoTabs() {
  const tabs = Array.from(document.querySelectorAll('.demo-tab-btn'));
  const panels = document.querySelectorAll('.demo-tab-panel');

  tabs.forEach((tab, index) => {
    tab.addEventListener('click', () => {
      activateTab(index);
    });

    // Keyboard accessibility for tablist
    tab.addEventListener('keydown', (e) => {
      let newIndex = index;
      if (e.key === 'ArrowRight') {
        newIndex = (index + 1) % tabs.length;
      } else if (e.key === 'ArrowLeft') {
        newIndex = (index - 1 + tabs.length) % tabs.length;
      } else if (e.key === 'Home') {
        newIndex = 0;
      } else if (e.key === 'End') {
        newIndex = tabs.length - 1;
      } else {
        return;
      }
      e.preventDefault();
      tabs[newIndex].focus();
      activateTab(newIndex);
    });
  });

  function activateTab(index) {
    const tab = tabs[index];
    if (!tab) return;

    tabs.forEach((t) => {
      t.classList.remove('active');
      t.setAttribute('aria-selected', 'false');
      t.setAttribute('tabindex', '-1');
    });
    panels.forEach((p) => {
      p.classList.remove('active');
      p.setAttribute('hidden', '');
    });

    tab.classList.add('active');
    tab.setAttribute('aria-selected', 'true');
    tab.setAttribute('tabindex', '0');

    const targetId = `panel-${tab.dataset.tab}`;
    const targetPanel = document.getElementById(targetId);

    if (targetPanel) {
      targetPanel.classList.add('active');
      targetPanel.removeAttribute('hidden');
      if (typeof gsap !== 'undefined') {
        gsap.fromTo(
          targetPanel,
          { opacity: 0, y: 10 },
          { opacity: 1, y: 0, duration: 0.4, ease: 'power2.out' }
        );
      }
    }
  }
}

/* ==========================================================================
   i18n helper
   ========================================================================== */
function i18nText(key, fallback, vars) {
  let text = fallback;
  if (
    typeof window !== 'undefined' &&
    window.RetinaXI18n &&
    typeof window.RetinaXI18n.t === 'function'
  ) {
    text = window.RetinaXI18n.t(key, vars || {}, fallback) || fallback;
  }
  // The loader interpolates catalog values but returns the fallback untouched.
  if (!vars) return text;
  return text.replace(/\{(\w+)\}/g, (match, name) =>
    Object.prototype.hasOwnProperty.call(vars, name) ? String(vars[name]) : match
  );
}

/* ==========================================================================
   RBAC Access Control Simulator (Issue #284)
   Calls get_role, has_permission and assign_role on the deployed access_control contract.
   ========================================================================== */
function initRBACSimulator() {
  const form = document.getElementById('rbac-form');
  const actionSelect = document.getElementById('rbac-action');
  const userInput = document.getElementById('input-patient-addr');
  const roleSelect = document.getElementById('rbac-role');
  const permissionSelect = document.getElementById('rbac-permission');
  const roleGroup = document.getElementById('rbac-role-group');
  const permissionGroup = document.getElementById('rbac-permission-group');
  const durationGroup = document.getElementById('rbac-duration-group');
  const durSlider = document.getElementById('dur-slider');
  const durVal = document.getElementById('dur-val');
  const submitBtn = document.getElementById('btn-grant-access');
  const previewCode = document.getElementById('preview-rbac-code');

  function readCall() {
    return {
      action: actionSelect ? actionSelect.value : 'get_role',
      user: userInput ? userInput.value.trim() : '',
      role: Number(roleSelect ? roleSelect.value : 1),
      permission: Number(permissionSelect ? permissionSelect.value : 1),
      hours: Number(durSlider ? durSlider.value : 24),
    };
  }

  function describeCall(call) {
    const user = call.user || 'G...';
    if (call.action === 'has_permission') {
      const permission = ACCESS_CONTROL_PERMISSIONS[call.permission];
      return `has_permission(user: ${user}, permission: ${permission} (${call.permission}))`;
    }
    if (call.action === 'assign_role') {
      const caller = FreighterWallet.address || '<connected wallet>';
      const role = ACCESS_CONTROL_ROLES[call.role];
      return `assign_role(caller: ${caller}, user: ${user}, role: ${role} (${call.role}), expires_at: now + ${call.hours * 3600} s)`;
    }
    return `get_role(user: ${user})`;
  }

  function describeResult(call, result) {
    if (call.action === 'get_role') {
      return `// Result: ${ACCESS_CONTROL_ROLES[result.role] || 'Unknown'} (${result.role})`;
    }
    if (call.action === 'has_permission') return `// Result: ${result.granted}`;
    return `// Result: confirmed in ledger ${result.ledger}\n// Transaction: ${result.hash}`;
  }

  function render(call, status, detail) {
    if (!previewCode) return;
    const network = FreighterWallet.network;
    const contractId = configuredContractId(network, 'access_control') || '(not configured)';
    previewCode.textContent = [
      `// Soroban RPC: contracts/access_control::${call.action}()`,
      `// Network: ${networkLabel(network)}`,
      `// Contract: ${contractId}`,
      describeCall(call),
      '',
      `// Status: ${status}`,
      detail,
    ]
      .filter(Boolean)
      .join('\n');
  }

  function renderReady() {
    render(readCall(), i18nText('demo.rbacReady', 'Ready'));
  }

  function showFieldsForAction() {
    const { action } = readCall();
    if (roleGroup) roleGroup.hidden = action !== 'assign_role';
    if (durationGroup) durationGroup.hidden = action !== 'assign_role';
    if (permissionGroup) permissionGroup.hidden = action !== 'has_permission';
    renderReady();
  }

  function runCall(call) {
    const network = FreighterWallet.network;
    if (call.action === 'has_permission') {
      return AccessControlClient.hasPermission(network, call.user, call.permission);
    }
    if (call.action === 'assign_role') {
      const expiresAt = Math.floor(Date.now() / 1000) + call.hours * 3600;
      return AccessControlClient.assignRole(network, call.user, call.role, expiresAt);
    }
    return AccessControlClient.getRole(network, call.user);
  }

  if (durSlider && durVal) {
    durSlider.addEventListener('input', (e) => {
      const hours = e.target.value;
      durVal.textContent = hours;
      durSlider.setAttribute('aria-valuenow', hours);
      durSlider.setAttribute('aria-valuetext', `${hours} ${i18nText('demo.hours', 'Hours')}`);
      renderReady();
    });
  }
  if (actionSelect) actionSelect.addEventListener('change', showFieldsForAction);
  [userInput, roleSelect, permissionSelect].forEach((el) => {
    if (el) el.addEventListener('change', renderReady);
  });

  // Default the target account to the connected wallet so a first call needs no typing.
  FreighterWallet.subscribe((state) => {
    if (state.connected && userInput && !userInput.value) userInput.value = state.address;
    renderReady();
  });

  if (form) {
    form.addEventListener('submit', async (e) => {
      e.preventDefault();
      const call = readCall();
      setButtonLoading(
        submitBtn,
        true,
        i18nText('demo.rbacLoading', 'Calling access_control via Soroban RPC...')
      );
      if (previewCode) previewCode.setAttribute('aria-busy', 'true');
      render(call, i18nText('demo.rbacPending', 'Pending...'));

      const outcome = await CrossContractCall.execute(`rbac-${call.action}`, () => runCall(call), {
        pendingMsg: i18nText('demo.rbacPending', 'Pending...'),
        successMsg: i18nText('demo.rbacSuccess', 'Contract call confirmed'),
        errorMsg: i18nText('demo.rbacError', 'Contract call failed'),
      });

      setButtonLoading(submitBtn, false);
      if (previewCode) previewCode.removeAttribute('aria-busy');
      if (outcome.status === 'success') {
        render(
          call,
          i18nText('demo.rbacSucceeded', 'Success'),
          describeResult(call, outcome.result)
        );
      } else if (outcome.status === 'error') {
        const reason = describeAccessControlError(outcome.error);
        render(call, i18nText('demo.rbacFailed', 'Failed'), `// Error: ${reason}`);
        if (window.showErrorFeedback) {
          window.showErrorFeedback(
            `${i18nText('demo.rbacError', 'Contract call failed')}: ${reason}`
          );
        }
      }
    });
  }

  showFieldsForAction();
}

/* ==========================================================================
   ZK Proof Simulator
   ========================================================================== */
function initZKSimulator() {
  const acuitySlider = document.getElementById('acuity-slider');
  const acuityVal = document.getElementById('acuity-val');
  const genZkBtn = document.getElementById('btn-gen-zk');
  const previewZkCode = document.getElementById('preview-zk-code');

  if (acuitySlider && acuityVal) {
    acuitySlider.addEventListener('input', (e) => {
      const val = e.target.value;
      acuityVal.textContent = `20/${val}`;
      acuitySlider.setAttribute('aria-valuenow', val);
      acuitySlider.setAttribute('aria-valuetext', `20/${val}`);
      updateZKPreview();
    });
  }

  if (genZkBtn) {
    const form = genZkBtn.closest('form');
    if (form) {
      form.addEventListener('submit', async (e) => {
        e.preventDefault();
        setButtonLoading(genZkBtn, true, i18nText('demo.zkLoading', 'Generating Groth16 Proof...'));
        if (window.showGlobalSpinner) {
          window.showGlobalSpinner(i18nText('demo.zkLoading', 'Generating Groth16 Proof...'));
        }

        const score = acuitySlider ? acuitySlider.value : '20';
        const zkContract = ContractRegistry.get('zk_verifier');
        let result = null;
        try {
          result = await SorobanRPC.invoke(
            'zk-proof',
            {
              patientAcuity: `20/${score}`,
              proofBytes: '0xPREPARED_ZK_PROOF_BYTES',
            },
            {
              delay: 1500,
              pendingMsg: `Transaction Pending: Verifying ZK proof on [zk_verifier] (${truncateMiddle(zkContract, 6, 6)})...`,
              successMsg: i18nText(
                'demo.zkSuccess',
                'Proof Verified Valid — On-Chain Confirmation Received'
              ),
              errorMsg: i18nText('demo.zkError', 'ZK Proof Verification Failed'),
            }
          );
        } catch (err) {
          if (window.showErrorFeedback) {
            window.showErrorFeedback(
              i18nText('demo.zkError', 'ZK Proof Verification Failed') +
                ': ' +
                (err.message || String(err))
            );
          }
        } finally {
          setButtonLoading(genZkBtn, false);
          if (window.hideGlobalSpinner) window.hideGlobalSpinner();
        }

        if (result && result.status === 'success') {
          updateZKPreview(true);
          genZkBtn.textContent = i18nText('demo.zkVerified', '✅ Proof Verified Valid!');
          window.setTimeout(() => {
            genZkBtn.textContent = i18nText('demo.generateProof', 'Generate Groth16 zk-SNARK');
          }, 2500);
        } else {
          genZkBtn.textContent = i18nText('demo.generateProof', 'Generate Groth16 zk-SNARK');
        }
      });
    }
  }

  function updateZKPreview(generated = false) {
    const score = acuitySlider ? acuitySlider.value : '20';
    const isValid = parseInt(score, 10) <= 40;
    const proofHex = generated ? '0x98f21a007b82f10d9e4a8b71...' : '0xPREPARED_ZK_PROOF_BYTES';
    const zkContract = ContractRegistry.get('zk_verifier');

    if (previewZkCode) {
      previewZkCode.textContent = `{
  "circuit": "contracts/zk_verifier::visual_acuity_proof",
  "contract_address": "${zkContract}",
  "patient_private_acuity": "20/${score}",
  "public_threshold": "Visual Acuity <= 20/40",
  "proof_bytes": "${proofHex}",
  "evaluation_result": ${isValid ? '"PASS_VERIFIED"' : '"FAIL_REQUIREMENT_NOT_MET"'},
  "status": "${generated ? 'ONCHAIN_VERIFIED' : 'READY_TO_SUBMIT'}",
  "patient_identity_revealed": false
}`;
    }
  }
}

/* ==========================================================================
   AI Oracle Rotation Simulator
   ========================================================================== */
function initAISimulator() {
  const aiStatusSelect = document.getElementById('select-ai-status');
  const testAiBtn = document.getElementById('btn-test-ai');
  const previewAiCode = document.getElementById('preview-ai-code');

  if (testAiBtn) {
    const form = testAiBtn.closest('form');
    if (form) {
      form.addEventListener('submit', async (e) => {
        e.preventDefault();
        const status = aiStatusSelect ? aiStatusSelect.value : 'healthy';
        setButtonLoading(
          testAiBtn,
          true,
          i18nText('demo.aiLoading', 'Evaluating Diagnostic Oracles...')
        );
        if (window.showGlobalSpinner) {
          window.showGlobalSpinner(i18nText('demo.aiLoading', 'Evaluating Diagnostic Oracles...'));
        }

        const aiContract = ContractRegistry.get('ai_integration');
        try {
          await SorobanRPC.invoke(
            'ai-diagnostic',
            { status },
            {
              delay: 1800,
              pendingMsg: `Transaction Pending: AI oracle cross-contract call on [ai_integration] (${truncateMiddle(aiContract, 6, 6)})...`,
              successMsg: i18nText(
                'demo.aiSuccess',
                'Diagnostic Complete — AI Oracle Response Confirmed'
              ),
              errorMsg: i18nText('demo.aiError', 'AI Oracle Call Failed'),
              simulateFailure: status === 'timeout',
            }
          );
        } catch (err) {
          if (window.showErrorFeedback) {
            window.showErrorFeedback(
              i18nText('demo.aiError', 'AI Oracle Call Failed') +
                ': ' +
                (err.message || String(err))
            );
          }
        } finally {
          setButtonLoading(testAiBtn, false);
          if (window.hideGlobalSpinner) window.hideGlobalSpinner();
        }

        if (status === 'timeout') {
          if (previewAiCode) {
            previewAiCode.textContent = `[AI_INTEGRATION] Primary Provider "AI_Vision_Alpha" TIMEOUT (500ms Exceeded).
[FAILOVER_TRIGGERED] Executing contracts/ai_integration::rotate_provider()
[PROVIDER_ROTATION] Degrading "AI_Vision_Alpha" Weight: 100 -> 0 (Status: Paused)
[SECONDARY_PROMOTED] Activated Secondary Oracle: "AI_Vision_Beta" (Weight: 90)
[DIAGNOSTIC_RESULT] Analysis Complete via Backup Node.
[EVENT_EMITTED] ProviderRotated(Primary: "AI_Vision_Beta", Reason: SLA_Timeout)`;
          }
          ToastSystem.warning(
            i18nText(
              'demo.aiPartial',
              'Partial failure: Primary oracle timed out, but failover succeeded.'
            )
          );
        } else if (previewAiCode) {
          previewAiCode.textContent = `[AI_INTEGRATION] Primary Provider Active: "AI_Vision_Alpha" (Weight: 100)
[ORACLE_CALL] Processing Retinal Scan CID: ipfs://QmX9z82...
[DIAGNOSTIC_RESULT] Diagnostics Confirmed: No Diabetic Retinopathy Detected.
[LATENCY] Response Time: 42ms (Within 100ms SLA Window)
[EVENT_EMITTED] ProviderStatusChecked(Active, Weight: 100)`;
        }

        testAiBtn.textContent = i18nText('demo.simulateDiagnostic', 'Simulate Diagnostic Request');
      });
    }
  }
}

/* ==========================================================================
   FHIR v4 Converter Simulator
   ========================================================================== */
function initFHIRSimulator() {
  const fhirTypeSelect = document.getElementById('select-fhir-type');
  const convertFhirBtn = document.getElementById('btn-convert-fhir');
  const previewFhirCode = document.getElementById('preview-fhir-code');

  if (convertFhirBtn) {
    const form = convertFhirBtn.closest('form');
    if (form) {
      form.addEventListener('submit', async (e) => {
        e.preventDefault();
        const type = fhirTypeSelect ? fhirTypeSelect.value : 'refraction';
        setButtonLoading(
          convertFhirBtn,
          true,
          i18nText('demo.fhirLoading', 'Mapping to FHIR v4 JSON...')
        );
        if (window.showGlobalSpinner) {
          window.showGlobalSpinner(i18nText('demo.fhirLoading', 'Mapping to FHIR v4 JSON...'));
        }

        const fhirContract = ContractRegistry.get('fhir');
        let result = null;
        try {
          result = await SorobanRPC.invoke(
            'fhir-convert',
            { type },
            {
              delay: 1000,
              pendingMsg: `Transaction Pending: FHIR v4 converter on [fhir] (${truncateMiddle(fhirContract, 6, 6)})...`,
              successMsg: i18nText(
                'demo.fhirSuccess',
                'FHIR v4 Payload Generated — Contract Response Confirmed'
              ),
              errorMsg: i18nText('demo.fhirError', 'FHIR Conversion Failed'),
            }
          );
        } catch (err) {
          if (window.showErrorFeedback) {
            window.showErrorFeedback(
              i18nText('demo.fhirError', 'FHIR Conversion Failed') +
                ': ' +
                (err.message || String(err))
            );
          }
        } finally {
          setButtonLoading(convertFhirBtn, false);
          if (window.hideGlobalSpinner) window.hideGlobalSpinner();
        }

        const fhirEffectiveDate =
          typeof window !== 'undefined' && window.RetinaXUtils && window.RetinaXUtils.formatFHIRDate
            ? window.RetinaXUtils.formatFHIRDate(new Date())
            : '2026-08-06T23:45:00Z';

        if (type === 'iop') {
          if (previewFhirCode) {
            previewFhirCode.textContent = `{
  "resourceType": "Observation",
  "status": "final",
  "code": {
    "coding": [{
      "system": "http://loinc.org",
      "code": "56844-4",
      "display": "Intraocular pressure by Tonometry"
    }]
  },
  "subject": { "reference": "Patient/GDC...PATIENT_KEY_99X" },
  "valueQuantity": {
    "value": 14.5,
    "unit": "mmHg",
    "system": "http://unitsofmeasure.org"
  },
  "effectiveDateTime": "${fhirEffectiveDate}"
}`;
          }
        } else if (previewFhirCode) {
          previewFhirCode.textContent = `{
  "resourceType": "DiagnosticReport",
  "status": "final",
  "code": {
    "coding": [{
      "system": "http://loinc.org",
      "code": "28886-0",
      "display": "Refraction examination"
    }]
  },
  "subject": { "reference": "Patient/GDC...PATIENT_KEY_99X" },
  "conclusion": "Normal refraction. Prescription: Right Eye -1.25 SPH, Left Eye -1.00 SPH",
  "effectiveDateTime": "${fhirEffectiveDate}"
}`;
        }

        if (result && result.status === 'success') {
          convertFhirBtn.textContent = i18nText('demo.fhirMapped', '✅ Mapped to FHIR v4!');
          window.setTimeout(() => {
            convertFhirBtn.textContent = i18nText('demo.generateFhir', 'Generate FHIR v4 Payload');
          }, 2500);
        } else {
          convertFhirBtn.textContent = i18nText('demo.generateFhir', 'Generate FHIR v4 Payload');
        }
      });
    }
  }
}

/* ==========================================================================
   Clinical Data Fetch Simulator
   ========================================================================== */
function initDataFetchSimulator() {
  const fetchBtn = document.getElementById('btn-fetch-data');
  const fetchIdle = document.getElementById('fetch-idle');
  const fetchPlaceholder = document.getElementById('fetch-placeholder');
  const fetchResult = document.getElementById('fetch-result-container');
  const fetchStatusLabel = document.getElementById('fetch-status-label');
  const fetchStatusIndicator = document.getElementById('fetch-status-indicator');

  if (fetchBtn) {
    const form = fetchBtn.closest('form');
    if (form) {
      form.addEventListener('submit', async (e) => {
        e.preventDefault();
        if (fetchIdle) fetchIdle.style.display = 'none';
        if (fetchResult) fetchResult.style.display = 'none';
        if (fetchPlaceholder) fetchPlaceholder.style.display = 'flex';

        setButtonLoading(fetchBtn, true, i18nText('demo.fetchLoading', 'Fetching from IPFS...'));
        if (window.showGlobalSpinner) {
          window.showGlobalSpinner(i18nText('demo.fetchLoading', 'Fetching from IPFS...'));
        }
        if (fetchStatusLabel) {
          fetchStatusLabel.textContent = i18nText(
            'demo.fetchProgress',
            'DATA_RETRIEVAL IN_PROGRESS'
          );
        }
        if (fetchStatusIndicator) {
          fetchStatusIndicator.textContent = i18nText('demo.fetchCid', 'FETCHING_CID');
        }

        const visionContract = ContractRegistry.get('vision_records');
        let result = null;
        try {
          result = await SorobanRPC.invoke(
            'data-fetch',
            {},
            {
              delay: 2500,
              pendingMsg: `Transaction Pending: Fetching encrypted data from [vision_records] (${truncateMiddle(visionContract, 6, 6)})...`,
              successMsg: i18nText(
                'demo.fetchSuccess',
                'Clinical Data Retrieved — Decryption Complete'
              ),
              errorMsg: i18nText('demo.fetchError', 'Data Fetch Failed'),
              failureRate: 0.1,
            }
          );
        } catch (err) {
          if (window.showErrorFeedback) {
            window.showErrorFeedback(
              i18nText('demo.fetchError', 'Data Fetch Failed') + ': ' + (err.message || String(err))
            );
          }
        } finally {
          setButtonLoading(fetchBtn, false);
          if (window.hideGlobalSpinner) window.hideGlobalSpinner();
        }

        if (result && result.status === 'success') {
          if (fetchPlaceholder) fetchPlaceholder.style.display = 'none';
          if (fetchResult) fetchResult.style.display = 'block';
          if (fetchStatusLabel) {
            fetchStatusLabel.textContent = i18nText(
              'demo.fetchSuccessStatus',
              'DATA_RETRIEVAL SUCCESS'
            );
          }
          if (fetchStatusIndicator) {
            fetchStatusIndicator.textContent = i18nText('demo.fetchDecrypted', 'DECRYPTED_PAYLOAD');
          }
          if (typeof gsap !== 'undefined' && fetchResult) {
            gsap.fromTo(
              fetchResult,
              { opacity: 0, y: 10 },
              { opacity: 1, y: 0, duration: 0.4, ease: 'power2.out' }
            );
          }
        } else {
          if (fetchPlaceholder) fetchPlaceholder.style.display = 'none';
          if (fetchIdle) fetchIdle.style.display = 'block';
          if (fetchStatusLabel) {
            fetchStatusLabel.textContent = i18nText(
              'demo.fetchFailedStatus',
              'DATA_RETRIEVAL FAILED'
            );
          }
          if (fetchStatusIndicator) {
            fetchStatusIndicator.textContent = i18nText('demo.fetchRetry', 'RETRY_AVAILABLE');
          }
          if (result && result.isPartialFailure) {
            ToastSystem.warning(
              i18nText(
                'demo.fetchPartial',
                'Partial data retrieved: Some records may be incomplete. Retry recommended.'
              )
            );
          }
        }

        fetchBtn.textContent = i18nText('demo.fetchButton', 'Fetch Clinical Data');
      });
    }
  }
}

/* ==========================================================================
   <modal-dialog> Custom Web Component Base Component
   ========================================================================== */
const ModalBase = typeof HTMLElement !== 'undefined' ? HTMLElement : class {};

class ModalDialog extends ModalBase {
  static get observedAttributes() {
    return ['open', 'title', 'size', 'closable'];
  }

  constructor() {
    super();
    this.handleKeydown = this.handleKeydown.bind(this);
    this.handleOverlayClick = this.handleOverlayClick.bind(this);
  }

  connectedCallback() {
    this.render();
    this.setupListeners();
    this.updateVisibility();
  }

  disconnectedCallback() {
    document.removeEventListener('keydown', this.handleKeydown);
  }

  attributeChangedCallback(name, oldValue, newValue) {
    if (oldValue === newValue) return;
    if (name === 'open') {
      this.updateVisibility();
    } else if (name === 'title') {
      const titleEl = this.querySelector('.modal-dialog-title');
      if (titleEl) titleEl.textContent = newValue || '';
    } else if (name === 'size') {
      const cardEl = this.querySelector('.modal-dialog-card');
      if (cardEl) {
        cardEl.className = `modal-dialog-card size-${newValue || 'md'}`;
      }
    }
  }

  get open() {
    return this.hasAttribute('open');
  }

  set open(val) {
    if (val) {
      this.setAttribute('open', '');
    } else {
      this.removeAttribute('open');
    }
  }

  get title() {
    return this.getAttribute('title') || '';
  }

  set title(val) {
    this.setAttribute('title', val);
  }

  get size() {
    return this.getAttribute('size') || 'md';
  }

  set size(val) {
    this.setAttribute('size', val);
  }

  get closable() {
    return !this.hasAttribute('closable') || this.getAttribute('closable') !== 'false';
  }

  show() {
    this.open = true;
  }

  openModal() {
    this.open = true;
  }

  close() {
    this.open = false;
  }

  closeModal() {
    this.open = false;
  }

  toggle() {
    this.open = !this.open;
  }

  updateVisibility() {
    const overlay = this.querySelector('.modal-dialog-overlay');
    if (!overlay) return;

    if (this.open) {
      this.previousActiveElement =
        typeof document !== 'undefined' && document.activeElement ? document.activeElement : null;
      overlay.classList.add('active');
      document.body.style.overflow = 'hidden';
      document.addEventListener('keydown', this.handleKeydown);
      this.dispatchEvent(new CustomEvent('modal-open', { bubbles: true, composed: true }));
      const closeBtn = this.querySelector('.modal-dialog-close-btn');
      if (closeBtn && typeof closeBtn.focus === 'function') closeBtn.focus();
    } else {
      overlay.classList.remove('active');
      document.body.style.overflow = '';
      document.removeEventListener('keydown', this.handleKeydown);
      this.dispatchEvent(new CustomEvent('modal-close', { bubbles: true, composed: true }));
      if (this.previousActiveElement && typeof this.previousActiveElement.focus === 'function') {
        try {
          this.previousActiveElement.focus();
        } catch (_) {}
      }
    }
  }

  handleKeydown(e) {
    if (e.key === 'Escape' && this.open && this.closable) {
      this.close();
    } else if (e.key === 'Tab' && this.open) {
      const card = this.querySelector('.modal-dialog-card') || this;
      const AccordionModule = typeof window !== 'undefined' ? window.Accordion : null;
      if (AccordionModule && typeof AccordionModule.trapFocus === 'function') {
        AccordionModule.trapFocus(card, e);
      }
    }
  }

  handleOverlayClick(e) {
    if (e.target.classList.contains('modal-dialog-overlay') && this.closable) {
      this.close();
    }
  }

  render() {
    if (this.querySelector('.modal-dialog-overlay')) return;

    const titleText = this.title;
    const sizeAttr = this.size;
    const isClosable = this.closable;

    const bodyContent = this.innerHTML;

    this.innerHTML = `
      <div class="modal-dialog-overlay" role="dialog" aria-modal="true" aria-label="${titleText}">
        <div class="modal-dialog-card size-${sizeAttr}">
          <div class="modal-dialog-header">
            <h3 class="modal-dialog-title">${titleText}</h3>
            ${isClosable ? `<button class="modal-dialog-close-btn" aria-label="Close modal">✕</button>` : ''}
          </div>
          <div class="modal-dialog-body">
            ${bodyContent}
          </div>
        </div>
      </div>
    `;
  }

  setupListeners() {
    const overlay = this.querySelector('.modal-dialog-overlay');
    const closeBtn = this.querySelector('.modal-dialog-close-btn');

    if (overlay) {
      overlay.addEventListener('click', this.handleOverlayClick);
    }

    if (closeBtn) {
      closeBtn.addEventListener('click', () => this.close());
    }
  }
}

if (typeof customElements !== 'undefined' && !customElements.get('modal-dialog')) {
  customElements.define('modal-dialog', ModalDialog);
}

/* ==========================================================================
   Modal Base Logic (Connect Wallet & Custom <modal-dialog> Triggering)
   ========================================================================== */
function initModal() {
  const modalOverlay = document.getElementById('modal-overlay');
  const customModal = document.getElementById('connect-wallet-dialog');
  const btnConnect = document.getElementById('btn-connect-wallet');
  const btnClose = document.getElementById('modal-close-btn');
  let modalPreviousActive = null;

  function openModal() {
    modalPreviousActive =
      typeof document !== 'undefined' && document.activeElement ? document.activeElement : null;
    if (customModal && typeof customModal.openModal === 'function') {
      customModal.openModal();
    } else if (modalOverlay) {
      modalOverlay.classList.add('active');
      document.body.style.overflow = 'hidden';
      if (btnClose && typeof btnClose.focus === 'function') btnClose.focus();
    }
  }

  function closeModal() {
    if (customModal && typeof customModal.closeModal === 'function') {
      customModal.closeModal();
    } else if (modalOverlay) {
      modalOverlay.classList.remove('active');
      document.body.style.overflow = '';
      if (modalPreviousActive && typeof modalPreviousActive.focus === 'function') {
        try {
          modalPreviousActive.focus();
        } catch (_) {}
      }
    }
  }

  if (btnConnect) {
    btnConnect.addEventListener('wallet-connect', (e) => {
      e.preventDefault();
      openModal();
    });

    btnConnect.addEventListener('wallet-disconnect', (e) => {
      e.preventDefault();
      FreighterWallet.disconnect();
    });
  }

  if (btnClose) {
    btnClose.addEventListener('click', closeModal);
  }

  if (modalOverlay) {
    modalOverlay.addEventListener('click', (e) => {
      if (e.target === modalOverlay) {
        closeModal();
      }
    });
  }

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && modalOverlay && modalOverlay.classList.contains('active')) {
      closeModal();
    } else if (e.key === 'Tab' && modalOverlay && modalOverlay.classList.contains('active')) {
      const AccordionModule = typeof window !== 'undefined' ? window.Accordion : null;
      if (AccordionModule && typeof AccordionModule.trapFocus === 'function') {
        AccordionModule.trapFocus(modalOverlay, e);
      }
    }
  });
}

/* ==========================================================================
   Freighter Wallet UI (Issue #283)
   Keeps the Connect Wallet button, network pill and wallet dialog in sync with FreighterWallet.
   ========================================================================== */
function initWallet() {
  const button = document.getElementById('btn-connect-wallet');
  const dialog = document.getElementById('connect-wallet-dialog');
  const freighterOption = document.getElementById('wallet-option-freighter');
  const albedoOption = document.getElementById('wallet-option-albedo');
  const xbullOption = document.getElementById('wallet-option-xbull');
  const installPrompt = document.getElementById('wallet-install-prompt');
  const status = document.getElementById('wallet-status');
  const networkSelect = document.getElementById('wallet-network-select');
  const networkPill = document.querySelector('.network-pill');
  const networkPillLabel = document.getElementById('network-pill-label');
  let wasConnected = false;
  let hadMismatch = false;

  if (albedoOption) {
    albedoOption.addEventListener('click', () => window.alert('Simulated: Connecting Albedo...'));
  }
  if (xbullOption) {
    xbullOption.addEventListener('click', () => window.alert('Simulated: Connecting xBull...'));
  }

  function setStatus(message) {
    if (!status) return;
    status.textContent = message;
    status.hidden = !message;
  }

  function render(state) {
    const label = networkLabel(state.network);
    const mismatch = i18nText(
      'wallet.mismatch',
      'Freighter is set to a different network. Switch it to {network} in the extension.',
      { network: label }
    );
    if (networkSelect) networkSelect.value = state.network;
    if (networkPillLabel) networkPillLabel.textContent = label;
    if (networkPill) {
      networkPill.setAttribute(
        'aria-label',
        i18nText('wallet.networkStatus', 'Network status: {network}', { network: label })
      );
    }
    if (button) {
      button.network = label;
      if (state.connected) button.connect(state.address);
      else if (button.connected) button.disconnect();
    }
    setStatus(state.networkMismatch ? mismatch : '');

    if (state.networkMismatch && !hadMismatch) ToastSystem.warning(mismatch);
    if (wasConnected && !state.connected) {
      ToastSystem.warning(i18nText('wallet.disconnected', 'Wallet disconnected'));
    }
    wasConnected = state.connected;
    hadMismatch = state.networkMismatch;
  }

  // Shows the install prompt when the extension is missing.
  async function checkFreighter() {
    const installed = await FreighterWallet.isInstalled();
    if (installPrompt) installPrompt.hidden = installed;
    return installed;
  }

  async function connectFreighter() {
    if (!(await checkFreighter())) return;
    setStatus(i18nText('wallet.connecting', 'Approve the connection in Freighter...'));
    if (button) button.setAttribute('loading', '');
    try {
      const address = await FreighterWallet.connect();
      ToastSystem.success(
        i18nText('wallet.connectedAria', 'Wallet connected: {address}', {
          address: truncateMiddle(address, 6, 4),
        })
      );
      if (!FreighterWallet.hasNetworkMismatch() && dialog && dialog.closeModal) dialog.closeModal();
    } catch (err) {
      const reason = err.message || String(err);
      setStatus(`${i18nText('wallet.connectFailed', 'Could not connect Freighter')}: ${reason}`);
      if (window.showErrorFeedback) window.showErrorFeedback(reason);
    } finally {
      if (button) button.removeAttribute('loading');
    }
  }

  const storedNetwork = readStoredNetwork();
  if (storedNetwork) FreighterWallet.network = storedNetwork;
  FreighterWallet.subscribe(render);
  render(FreighterWallet.getState());

  if (dialog) dialog.addEventListener('modal-open', checkFreighter);
  if (freighterOption) {
    freighterOption.addEventListener('click', connectFreighter);
    freighterOption.addEventListener('keydown', (e) => {
      if (e.key !== 'Enter' && e.key !== ' ') return;
      e.preventDefault();
      connectFreighter();
    });
  }
  if (networkSelect) {
    networkSelect.addEventListener('change', (e) => {
      FreighterWallet.setNetwork(e.target.value);
      writeStoredNetwork(e.target.value);
    });
  }
  // The i18n loader resets translated text, including the network pill, on language change.
  document.addEventListener('retinax:languagechange', () => render(FreighterWallet.getState()));
}

/* ==========================================================================
   Site Navigation Accessibility & Active States
   ========================================================================== */
function initNavigationA11y() {
  const navLinks = document.querySelectorAll('.nav-links .nav-link');
  if (!navLinks.length) return;

  // Click handler to set aria-current="page"
  navLinks.forEach((link) => {
    link.addEventListener('click', () => {
      navLinks.forEach((l) => l.removeAttribute('aria-current'));
      link.setAttribute('aria-current', 'page');
    });
  });

  // Track active section on scroll
  const sectionIds = ['overview', 'privacy', 'ai-oracle', 'demo', 'contracts'];
  const sections = sectionIds.map((id) => document.getElementById(id)).filter(Boolean);

  if ('IntersectionObserver' in window && sections.length) {
    const observer = new window.IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            const currentId = entry.target.id;
            navLinks.forEach((link) => {
              const href = link.getAttribute('href');
              if (href === `#${currentId}`) {
                link.setAttribute('aria-current', 'page');
              } else {
                link.removeAttribute('aria-current');
              }
            });
          }
        });
      },
      {
        rootMargin: '-20% 0px -70% 0px',
        threshold: 0,
      }
    );

    sections.forEach((sec) => observer.observe(sec));
  }
}

// Expose for Node/test environments and direct browser globals.
(function exposeSimulators(root) {
  const api = {
    initGSAPAnimations,
    initDemoTabs,
    i18nText,
    initRBACSimulator,
    initZKSimulator,
    initAISimulator,
    initFHIRSimulator,
    initDataFetchSimulator,
    ModalDialog,
    initModal,
    initWallet,
    initNavigationA11y,
  };
  for (const [k, v] of Object.entries(api)) {
    if (typeof v !== 'undefined') root[k] = v;
  }
})(typeof window !== 'undefined' ? window : globalThis);
