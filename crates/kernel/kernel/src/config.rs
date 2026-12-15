// @relation(SPH-KRN-003, SPH-KRN-004, SPH-KRN-007, SPH-KRN-054, SPH-KRN-082, SPH-STK-001, SPH-STK-013, SPH-KRN-086, SPH-KRN-089, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The kernel configuration, decoded from the image table and validated (SPH-KRN-003,
//! SPH-KRN-004). Decode and validation are separate functions (SPH-KRN-007).

#[cfg(hax)]
use hax_lib::Prop;
use hs_sophron_table::{Band, GRANT_FAULT_REPORT, GRANT_SELF_TEST, Table, TaskEntry};
#[cfg(hax)]
use hs_sophron_task::task_has_bit;
use hs_sophron_task::{
    INTERRUPT_CAPACITY, MAX_INTERRUPTS, MAX_TASKS, TASK_CAPACITY, TaskIndex, TaskMask,
};

/// The maximum number of interrupts of one core: the interrupt capacity (SPH-KRN-004,
/// SPH-KRN-087).
pub const MAX_IRQS: usize = MAX_INTERRUPTS;

/// A rule of SPH-KRN-004 that the image table breaks.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// The table bytes are not a valid image table.
    Table(hs_sophron_table::ParseError),
    /// The table holds no task, or more tasks than the capacity of the kernel.
    TaskCount,
    /// The table holds more than [`MAX_IRQS`] interrupts.
    IrqCount,
    /// A capacity that the table states differs from the capacity of the kernel (SPH-KRN-088).
    Capacity,
    /// The priority of a task is not its position in the table.
    PriorityOrder,
    /// A QM task has a higher priority than a safety task.
    BandOrder,
    /// The supervisor is not a safety task of the table.
    Supervisor,
    /// A task has a budget of zero.
    ZeroBudget,
    /// A task has a period of zero, a period budget of zero, a period budget greater than its
    /// period, or a budget greater than its period budget (SPH-KRN-054).
    Period,
    /// A task may send to a task that is not of higher priority, or not in the table.
    SendPermission,
    /// A QM task may post to a safety task, or a task may post outside the table.
    PostPermission,
    /// An interrupt owner is not in the table, or two interrupts have the same number.
    Irq,
    /// A QM task has the fault report, and the image or the kernel is not a debug build
    /// (SPH-KRN-082), or a task that is not a safety task has the self-test grant (SPH-KRN-086).
    Grant,
}

/// The configuration of one task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskConfig {
    /// The band.
    pub band: Band,
    /// The priority. 0 is the highest.
    pub priority: u8,
    /// The budget of one activation in microseconds.
    pub budget_us: u64,
    /// The period in microseconds (SPH-KRN-052).
    pub period_us: u64,
    /// The processor time that the task may use in one period, in microseconds (SPH-KRN-052).
    pub period_budget_us: u64,
    /// The send permission mask.
    pub send_mask: TaskMask,
    /// The post permission mask.
    pub post_mask: TaskMask,
    /// The privileged calls of the task (SPH-KRN-080, SPH-KRN-081, SPH-SHIM-060).
    pub grants: u8,
}

impl TaskConfig {
    const UNUSED: TaskConfig = TaskConfig {
        band: Band::Qm,
        priority: u8::MAX,
        budget_us: 0,
        period_us: 0,
        period_budget_us: 0,
        send_mask: 0,
        post_mask: 0,
        grants: 0,
    };

    fn from_entry(entry: &TaskEntry) -> TaskConfig {
        TaskConfig {
            band: entry.band,
            priority: entry.priority,
            budget_us: u64::from(entry.budget_us),
            period_us: u64::from(entry.period_us),
            period_budget_us: u64::from(entry.period_budget_us),
            send_mask: entry.send_mask,
            post_mask: entry.post_mask,
            grants: entry.grants,
        }
    }
}

/// The configuration of one interrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrqConfig {
    /// The interrupt number.
    pub irq: u8,
    /// The owner task.
    pub owner: TaskIndex,
    /// The notification bits to post.
    pub bits: u32,
}

impl IrqConfig {
    const UNUSED: IrqConfig = IrqConfig {
        irq: 0,
        owner: TaskIndex(0),
        bits: 0,
    };
}

/// A kernel configuration for a capacity of `N` tasks. [`Config::validate`] checks the rules of
/// SPH-KRN-004 on it. A task mask has 32 bits, so a capacity above [`MAX_TASKS`] holds no more
/// tasks than [`MAX_TASKS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config<const N: usize = MAX_TASKS> {
    /// The number of tasks.
    pub task_count: u8,
    /// The task configurations; entries at and after `task_count` are unused.
    pub tasks: [TaskConfig; N],
    /// The number of interrupts.
    pub irq_count: u8,
    /// The interrupt configurations; entries at and after `irq_count` are unused.
    pub irqs: [IrqConfig; MAX_IRQS],
    /// The supervisor.
    pub supervisor: TaskIndex,
    /// The notification bits of a fault report.
    pub fault_bits: u32,
    /// True when the image table marks a debug image (SPH-KRN-082).
    pub debug_image: bool,
}

impl<const N: usize> Config<N> {
    /// An empty configuration, for the halted state.
    pub const EMPTY: Config<N> = Config {
        task_count: 0,
        tasks: [TaskConfig::UNUSED; N],
        irq_count: 0,
        irqs: [IrqConfig::UNUSED; MAX_IRQS],
        supervisor: TaskIndex(0),
        fault_bits: 0,
        debug_image: false,
    };

    /// The largest task count: `N`, but not more than the bits of a task mask.
    pub const CAPACITY: usize = if N < MAX_TASKS { N } else { MAX_TASKS };

    /// Gives the configuration of a task, or `None` outside the table.
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Config<N>, |result| config_found(result, config_of(self, index.0))))]
    pub fn task(&self, index: TaskIndex) -> Option<&TaskConfig> {
        if index.0 >= self.task_count {
            return None;
        }
        self.tasks.get(index.as_usize())
    }

    /// Gives the mask of the tasks of the configuration.
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Config<N>, |result| mask_holds(result, self.task_count)))]
    pub fn task_mask(&self) -> TaskMask {
        mask_below(self.task_count)
    }

    /// Gives the table index of an interrupt number, or `None`.
    ///
    /// The loops of the configuration run over an index, so that hax extracts each of them with
    /// its invariant (SPH-PROC-059).
    pub fn irq_index(&self, irq: u8) -> Option<usize> {
        let mut found = None;
        for index in 0..usize::from(self.irq_count) {
            let Some(entry) = self.irqs.get(index) else {
                break;
            };
            if entry.irq == irq {
                found = Some(index);
                break;
            }
        }
        found
    }

    /// @relation(SPH-KRN-088, scope=function)
    /// Decodes the configuration from image table bytes into this value, without the rules of
    /// SPH-KRN-004 that relate the records (SPH-KRN-007). The value holds the decoded records when
    /// the call gives `Ok`, and is [`Config::EMPTY`] when it gives an error. The decode writes the
    /// value in place, so that no configuration is on the stack of the caller (SPH-KRN-089).
    ///
    /// # Errors
    ///
    /// Gives an error when the bytes are not an image table, when a capacity that the table states
    /// differs from the capacity of the kernel (SPH-KRN-088), or when the counts are outside the
    /// capacity of the kernel.
    pub fn decode(&mut self, bytes: &[u8]) -> Result<(), ConfigError> {
        *self = Config::EMPTY;
        let parsed = Table::parse(bytes);
        let Ok(table) = parsed else {
            return Err(table_error(parsed));
        };
        let header = table.header();
        let capacities_match = header.task_capacity == TASK_CAPACITY
            && header.interrupt_capacity == INTERRUPT_CAPACITY;
        if !capacities_match {
            return Err(ConfigError::Capacity);
        }
        let task_count_ok =
            header.task_count >= 1 && usize::from(header.task_count) <= Self::CAPACITY;
        if !task_count_ok {
            return Err(ConfigError::TaskCount);
        }
        if usize::from(header.irq_count) > MAX_IRQS {
            return Err(ConfigError::IrqCount);
        }
        self.task_count = header.task_count;
        self.irq_count = header.irq_count;
        self.supervisor = TaskIndex(header.supervisor);
        self.fault_bits = header.fault_bits;
        self.debug_image = header.debug_image;
        copy_records(&table, self);
        Ok(())
    }

    /// Checks the rules of SPH-KRN-004 on the configuration (SPH-KRN-007).
    ///
    /// # Errors
    ///
    /// Gives the first rule of SPH-KRN-004 that the configuration breaks.
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Config<N>, |result| validated_ok(self, &result)))]
    pub fn validate(&self) -> Result<(), ConfigError> {
        let task_count_ok = self.task_count >= 1 && usize::from(self.task_count) <= Self::CAPACITY;
        if !task_count_ok {
            return Err(ConfigError::TaskCount);
        }
        if usize::from(self.irq_count) > MAX_IRQS {
            return Err(ConfigError::IrqCount);
        }
        let Some(error) = self.find_error() else {
            #[cfg(hax)]
            hax_lib::fstar!("lemma_validated v_N self");
            return Ok(());
        };
        Err(error)
    }

    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Config<N>, |result| no_error_sends_ok(self, result)))]
    fn find_error(&self) -> Option<ConfigError> {
        let task_error = self.find_task_error();
        let None = task_error else {
            return task_error;
        };
        let Some(supervisor) = self.task(self.supervisor) else {
            return Some(ConfigError::Supervisor);
        };
        if supervisor.band != Band::Safety {
            return Some(ConfigError::Supervisor);
        }
        self.find_irq_error()
    }

    // The loops of the validation take no early exit and keep the first error that they find, so
    // that hax extracts each of them with its invariant (SPH-PROC-059).
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Config<N>, |result| no_error_sends_ok(self, result)))]
    fn find_task_error(&self) -> Option<ConfigError> {
        let mut found = None;
        for index in 0..self.task_count {
            #[cfg(hax)]
            hax_lib::loop_invariant!(|index: u8| sends_ok_below(self, found, index));
            let None = found else {
                continue;
            };
            found = self.task_error(TaskIndex(index));
        }
        found
    }

    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Config<N>, |result| no_error_task_sends_ok(self, index.0, result)))]
    fn task_error(&self, index: TaskIndex) -> Option<ConfigError> {
        let Some(task) = self.task(index) else {
            return Some(ConfigError::TaskCount);
        };
        self.check_task(index, task)
    }

    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Config<N>, |result| no_error_sends_within(self, task.send_mask, result)))]
    fn check_task(&self, index: TaskIndex, task: &TaskConfig) -> Option<ConfigError> {
        if task.priority != index.0 {
            return Some(ConfigError::PriorityOrder);
        }
        if task.budget_us == 0 {
            return Some(ConfigError::ZeroBudget);
        }
        if !period_valid(task) {
            return Some(ConfigError::Period);
        }
        if !self.grant_valid(task) {
            return Some(ConfigError::Grant);
        }
        let pair_error = self.find_pair_error(index, task);
        let None = pair_error else {
            return pair_error;
        };
        let table_mask = mask_below(self.task_count);
        let sends_outside = task.send_mask & !table_mask != 0;
        if sends_outside {
            return Some(ConfigError::SendPermission);
        }
        #[cfg(hax)]
        hax_lib::fstar!("lemma_sends_within ${task}.f_send_mask self.f_task_count ${table_mask}");
        let posts_outside = task.post_mask & !table_mask != 0;
        if posts_outside {
            return Some(ConfigError::PostPermission);
        }
        None
    }

    /// Gives the first rule of SPH-KRN-004 that task `index` and another task of the configuration
    /// break together, or `None`.
    fn find_pair_error(&self, index: TaskIndex, task: &TaskConfig) -> Option<ConfigError> {
        let mut found = None;
        for other in 0..self.task_count {
            let None = found else {
                continue;
            };
            let other_index = TaskIndex(other);
            let Some(other) = self.task(other_index) else {
                found = Some(ConfigError::TaskCount);
                continue;
            };
            found = check_pair(index, task, other_index, other);
        }
        found
    }

    /// Tells whether the grants of a task obey SPH-KRN-082 and SPH-KRN-086: a QM task has the fault
    /// report only in a debug image that a debug kernel runs, an unclaimed task never has it, and
    /// only a safety task has the self-test grant, in each image.
    fn grant_valid(&self, task: &TaskConfig) -> bool {
        let reports = task.grants & GRANT_FAULT_REPORT != 0;
        let unclaimed_reports = task.band == Band::Unclaimed && reports;
        let qm_reports = task.band == Band::Qm && reports;
        let debug = self.debug_image && cfg!(debug_assertions);
        let tests_itself = task.grants & GRANT_SELF_TEST != 0;
        let lower_band_tests = task.band != Band::Safety && tests_itself;
        !unclaimed_reports && (!qm_reports || debug) && !lower_band_tests
    }

    fn find_irq_error(&self) -> Option<ConfigError> {
        for index in 0..usize::from(self.irq_count) {
            let Some(entry) = self.irqs.get(index) else {
                return Some(ConfigError::IrqCount);
            };
            let owner_known = entry.owner.0 < self.task_count;
            let first_with_number = self.irq_index(entry.irq) == Some(index);
            let valid = owner_known && first_with_number;
            if !valid {
                return Some(ConfigError::Irq);
            }
        }
        None
    }
}

/// Gives a mask with the bits of the first `count` tasks set.
///
/// The function compares the count with the capacity and does not call `checked_shl`, because the
/// F\* library of the hax pin gives no model of `checked_shl` (SPH-PROC-059).
#[cfg_attr(hax, hax_lib::ensures(|result| mask_holds(result, count)))]
fn mask_below(count: u8) -> TaskMask {
    if usize::from(count) >= MAX_TASKS {
        #[cfg(hax)]
        hax_lib::fstar!("lemma_mask_all $count");
        return TaskMask::MAX;
    }
    #[cfg(hax)]
    hax_lib::fstar!("lemma_mask_part $count");
    (TaskMask::from(1u8) << count).wrapping_sub(1)
}

/// Checks the rules of SPH-KRN-004 that relate two tasks.
fn check_pair(
    index: TaskIndex,
    task: &TaskConfig,
    other_index: TaskIndex,
    other: &TaskConfig,
) -> Option<ConfigError> {
    let same_task = index == other_index;
    if same_task {
        let sends_to_self = task.send_mask & index.bit() != 0;
        if sends_to_self {
            return Some(ConfigError::SendPermission);
        }
        return None;
    }
    let lower_band = other.band.is_above(task.band);
    if lower_band && task.priority < other.priority {
        return Some(ConfigError::BandOrder);
    }
    let may_send = task.send_mask & other_index.bit() != 0;
    if may_send && other.priority > task.priority {
        return Some(ConfigError::SendPermission);
    }
    let may_post = task.post_mask & other_index.bit() != 0;
    if may_post && lower_band {
        return Some(ConfigError::PostPermission);
    }
    None
}

// Index loops, not `iter_mut`, because hax extracts no mutation through an iterator of `&mut`
// (HAX0003, SPH-PROC-059).
fn copy_records<const N: usize>(table: &Table<'_>, config: &mut Config<N>) {
    for index in 0..N {
        let Ok(at) = u8::try_from(index) else {
            return;
        };
        let Some(entry) = table.task(at) else {
            continue;
        };
        // HA-NO-PANIC site allowance: `index` is below N, the length of `tasks`.
        #[allow(clippy::indexing_slicing, reason = "index < N, the length of tasks")]
        {
            config.tasks[index] = TaskConfig::from_entry(&entry);
        }
    }
    for index in 0..MAX_IRQS {
        let Ok(at) = u8::try_from(index) else {
            return;
        };
        let Some(entry) = table.irq(at) else {
            continue;
        };
        // HA-NO-PANIC site allowance: `index` is below MAX_IRQS, the length of `irqs`.
        #[allow(
            clippy::indexing_slicing,
            reason = "index < MAX_IRQS, the length of irqs"
        )]
        {
            config.irqs[index] = IrqConfig {
                irq: entry.irq,
                owner: TaskIndex(entry.owner),
                bits: entry.bits,
            };
        }
    }
}

fn table_error(result: Result<Table<'_>, hs_sophron_table::ParseError>) -> ConfigError {
    let Err(error) = result else {
        return ConfigError::TaskCount;
    };
    ConfigError::Table(error)
}

/// Tells whether the period and the period budget of a task obey SPH-KRN-054: neither is zero, the
/// period budget is not greater than the period, and the budget is not greater than the period
/// budget.
fn period_valid(task: &TaskConfig) -> bool {
    let nonzero = task.period_us != 0 && task.period_budget_us != 0;
    let fits_period = task.period_budget_us <= task.period_us;
    let holds_budget = task.budget_us <= task.period_budget_us;
    nonzero && fits_period && holds_budget
}

// The properties of the configuration that the F* proof of the kernel step reads (SPH-PROC-059).
// They are in this module, so that the contracts of the validation name them with no cycle of
// modules; only the hax frontend builds them. The F* lemmas name some of them in text that rustc
// does not read.

/// Gives the send mask of task `task` of a configuration, or 0 outside the array.
#[cfg(hax)]
pub(crate) fn send_mask_of<const N: usize>(config: &Config<N>, task: u8) -> TaskMask {
    let Some(entry) = config.tasks.get(usize::from(task)) else {
        return 0;
    };
    entry.send_mask
}

/// Tells whether the task count of a configuration is one or more, and not more than the capacity
/// of the kernel and of a task mask.
#[cfg(hax)]
pub(crate) fn count_ok<const N: usize>(config: &Config<N>) -> bool {
    let count = usize::from(config.task_count);
    count >= 1 && count <= N && count <= MAX_TASKS
}

/// Gives the count bound of [`count_ok`] in terms of the `u8` count, so that a proof reads it with
/// no integer conversion.
#[cfg(hax)]
#[hax_lib::fstar::after(
    r#"
let lemma_count_ok (v_N: usize) (c: Hs_sophron_kernel.Config.t_Config v_N)
    : Lemma (count_ok v_N c ==>
               v c.Hs_sophron_kernel.Config.f_task_count >= 1 /\
               v c.Hs_sophron_kernel.Config.f_task_count <= v v_N /\
               v c.Hs_sophron_kernel.Config.f_task_count <= 32) = ()
"#
)]
#[allow(dead_code, reason = "the anchor carries the F* lemma after it")]
fn count_ok_anchor() {}

/// Tells whether task `task` may send to task `to` only when `to` is a task of the configuration.
#[cfg(hax)]
pub(crate) fn sends_inside<const N: usize>(config: &Config<N>, task: u8, to: u8) -> bool {
    let count = config.task_count;
    let permitted = task_has_bit(send_mask_of(config, task), to);
    task >= count || !permitted || to < count
}

/// Tells whether no task of a configuration may send outside it. The predicate is opaque; the
/// lemma after it gives the rule for one pair of tasks.
#[cfg(hax)]
#[hax_lib::fstar::before(r#"[@@ "opaque_to_smt"]"#)]
#[cfg(hax)]
#[hax_lib::fstar::after(
    r#"
let lemma_sends_ok (v_N: usize) (c: Hs_sophron_kernel.Config.t_Config v_N) (task to: u8)
    : Lemma (sends_ok v_N c ==> sends_inside v_N c task to) =
  reveal_opaque (`%sends_ok) (sends_ok v_N c)
"#
)]
pub(crate) fn sends_ok<const N: usize>(config: &Config<N>) -> Prop {
    // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
    hax_lib::forall(|task: u8| {
        // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
        hax_lib::forall(|to: u8| sends_inside(config, task, to))
    })
}

/// Tells whether `mask` holds exactly the tasks below `count` that have a bit: the contract of
/// the task mask of a configuration. The lemmas after it prove it for both forms of the mask, and
/// give the send rule that the validation checks with it.
#[cfg(hax)]
#[hax_lib::fstar::after(
    r#"
let lemma_mask_all (count: u8)
    : Lemma (requires v count >= 32) (ensures mask_holds (mk_u32 4294967295) count) =
  Classical.forall_intro Hs_sophron_task.Abi.lemma_task_has_bit_all

let lemma_mask_part (count: u8)
    : Lemma (requires v count < 32)
      (ensures mask_holds
        (Core_models.Num.impl_u32__wrapping_sub
          ((Core_models.Convert.f_from #u32 #u8 #FStar.Tactics.Typeclasses.solve (mk_u8 1) <: u32)
            <<! count) (mk_u32 1)) count) =
  Hs_sophron_task.Abi.lemma_task_has_bit_below
    (Core_models.Convert.f_from #u32 #u8 #FStar.Tactics.Typeclasses.solve (mk_u8 1)) count

"#
)]
pub(crate) fn mask_holds(mask: TaskMask, count: u8) -> Prop {
    // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
    hax_lib::forall(|task: u8| {
        task_has_bit(mask, task) == (task < count && usize::from(task) < MAX_TASKS)
    })
}

/// Tells whether each task that `mask` holds is below `count`. The lemma after it gives the rule
/// that the check of the send mask against the task mask proves.
#[cfg(hax)]
#[hax_lib::fstar::after(
    r#"
let lemma_sends_within (send: u32) (count: u8) (mask: u32)
    : Lemma
      (requires mask_holds mask count /\ (send &. (~.mask)) =. mk_u32 0)
      (ensures within send count) =
  let each (t: u8) : Lemma (Hs_sophron_task.Abi.task_has_bit send t ==> v t < v count) =
    if v t < 32 then begin
      Hs_sophron_task.Abi.lemma_task_has_bit_and send (~.mask) t;
      Hs_sophron_task.Abi.lemma_task_has_bit_not mask t;
      Hs_sophron_task.Abi.lemma_task_has_bit_zero t
    end
  in
  Classical.forall_intro each
"#
)]
pub(crate) fn within(mask: TaskMask, count: u8) -> Prop {
    // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
    hax_lib::forall(|task: u8| hax_lib::implies(task_has_bit(mask, task), task < count))
}

/// Tells whether a check that found no error gives that the send mask `mask` holds only tasks of
/// the configuration.
#[cfg(hax)]
pub(crate) fn no_error_sends_within<const N: usize>(
    config: &Config<N>,
    mask: TaskMask,
    result: Option<ConfigError>,
) -> Prop {
    let Some(_) = result else {
        return within(mask, config.task_count);
    };
    Prop::from(true)
}

/// Tells whether task `task` may send only to tasks of the configuration.
#[cfg(hax)]
pub(crate) fn task_sends_ok<const N: usize>(config: &Config<N>, task: u8) -> Prop {
    // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
    hax_lib::forall(|to: u8| sends_inside(config, task, to))
}

/// Gives the configuration of task `task`, or `None` outside the configuration: the result of
/// [`Config::task`].
#[cfg(hax)]
pub(crate) fn config_of<const N: usize>(config: &Config<N>, task: u8) -> Option<TaskConfig> {
    if task >= config.task_count {
        return None;
    }
    let Some(entry) = config.tasks.get(usize::from(task)) else {
        return None;
    };
    Some(*entry)
}

/// Tells whether the result of [`Config::task`] is `expected`.
#[cfg(hax)]
pub(crate) fn config_found(result: Option<&TaskConfig>, expected: Option<TaskConfig>) -> Prop {
    let Some(found) = result else {
        return hax_lib::prop::constructors::eq(expected, None);
    };
    hax_lib::prop::constructors::eq(expected, Some(*found))
}

/// Tells whether a check of task `task` that found no error gives its send rule.
#[cfg(hax)]
pub(crate) fn no_error_task_sends_ok<const N: usize>(
    config: &Config<N>,
    task: u8,
    result: Option<ConfigError>,
) -> Prop {
    let Some(_) = result else {
        return task_sends_ok(config, task);
    };
    Prop::from(true)
}

/// Tells whether a check of the tasks below `done` that found no error gives the send rule of
/// each of them.
#[cfg(hax)]
pub(crate) fn sends_ok_below<const N: usize>(
    config: &Config<N>,
    found: Option<ConfigError>,
    done: u8,
) -> Prop {
    let Some(_) = found else {
        // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
        return hax_lib::forall(|task: u8| {
            hax_lib::implies(task < done, task_sends_ok(config, task))
        });
    };
    Prop::from(true)
}

/// Tells whether a check of the configuration that found no error gives the send rule of each
/// task of it. hax writes [`Config::find_task_error`] and [`Config::find_error`] after it, and the
/// options after it raise the resource limit of their proofs until [`validated_ok`]. The proof of the
/// loop invariant needs more than the default limit when F\* checks this module on its own. hax gives
/// a method of an `impl` block no options of its own, so the options go on the functions around it.
#[cfg(hax)]
#[hax_lib::fstar::after(r#"#push-options "--z3rlimit 60""#)]
pub(crate) fn no_error_sends_ok<const N: usize>(
    config: &Config<N>,
    result: Option<ConfigError>,
) -> Prop {
    sends_ok_below(config, result, config.task_count)
}

/// Tells whether a validation result that accepts a configuration gives a valid task count and no
/// send permission outside the configuration. The lemma after it gives both from the checks of
/// [`Config::validate`].
#[cfg(hax)]
#[hax_lib::fstar::before(r#"#pop-options"#)]
#[hax_lib::fstar::after(
    r#"
let lemma_validated (v_N: usize) (c: t_Config v_N)
    : Lemma
      (requires
        v c.f_task_count >= 1 /\ v c.f_task_count <= v (impl_2__CAPACITY v_N) /\
        no_error_sends_ok v_N c Core_models.Option.Option_None)
      (ensures validated_ok v_N c (Core_models.Result.Result_Ok ())) =
  assert (v (impl_2__CAPACITY v_N) <= v v_N /\ v (impl_2__CAPACITY v_N) <= 32);
  reveal_opaque (`%sends_ok) (sends_ok v_N c);
  let each (task to: u8) : Lemma (sends_inside v_N c task to) =
    if v task < v c.f_task_count then assert (task_sends_ok v_N c task)
  in
  Classical.forall_intro_2 each
"#
)]
pub(crate) fn validated_ok<const N: usize>(
    config: &Config<N>,
    result: &Result<(), ConfigError>,
) -> Prop {
    let Ok(()) = result else {
        return Prop::from(true);
    };
    Prop::from(count_ok(config)) & sends_ok(config)
}
