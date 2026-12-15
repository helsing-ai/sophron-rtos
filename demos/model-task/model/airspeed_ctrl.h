// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// An airspeed controller with the class shape of Simulink Embedded Coder output for an Arm
// Cortex-M (ert.tlc, C++ class interface): a class with external input and output structures,
// `setExternalInputs`, `getExternalOutputs`, `initialize` and `step`, block states, and an exported
// tunable parameter. It is written for Sophron as a stand-in: a generated model replaces it behind
// the adapter `integration/model_task.h` with no change to the task (DEMO-QEMU-003).
//
// The law is a proportional-integral controller of the thrust fraction with a feed-forward of the
// drag, saturated to 0 to 1, with anti-windup by conditional integration. It steps at 100 Hz.
#ifndef AIRSPEED_CTRL_H
#define AIRSPEED_CTRL_H

#include "rtwtypes.h"

// The initial condition of the integrator output in newtons: an exported tunable parameter, as
// Embedded Coder declares one with an exported global storage class. The adapter sets it before
// `initialize()`.
extern real_T airspeed_integ_ic_N;

class airspeed_ctrl final
{
 public:
  // The block states.
  struct DW_airspeed_ctrl_T {
    real_T Integrator_DSTATE;
    boolean_T Saturated_DSTATE;
  };

  // The external inputs.
  struct ExtU_airspeed_ctrl_T {
    real_T V_tas_cmd_m_s;
    real_T V_tas_m_s;
    real_T h_agl_m;
    real_T mass_kg;
  };

  // The external outputs.
  struct ExtY_airspeed_ctrl_T {
    real_T thrust_frac;
    real_T V_err_m_s;
    real_T integrator_N;
  };

  airspeed_ctrl(airspeed_ctrl const &) = delete;
  airspeed_ctrl &operator=(airspeed_ctrl const &) & = delete;
  airspeed_ctrl(airspeed_ctrl &&) = delete;
  airspeed_ctrl &operator=(airspeed_ctrl &&) = delete;

  void setExternalInputs(const ExtU_airspeed_ctrl_T *pExtU)
  {
    airspeed_ctrl_U = *pExtU;
  }

  const ExtY_airspeed_ctrl_T &getExternalOutputs() const
  {
    return airspeed_ctrl_Y;
  }

  void initialize();
  void step();

  airspeed_ctrl();
  ~airspeed_ctrl();

 private:
  ExtU_airspeed_ctrl_T airspeed_ctrl_U;
  ExtY_airspeed_ctrl_T airspeed_ctrl_Y;
  DW_airspeed_ctrl_T airspeed_ctrl_DW;
};

#endif
