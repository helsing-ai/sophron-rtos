// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// The adapter between the C interface of model_task.h and the C++ class airspeed_ctrl.
//
// The task image runs no static constructors and registers no destructors (SPH-AC-042), so the model
// object is constructed in place by model_initialize, in storage that the task start code zeroes.
#include "model_task.h"
#include "airspeed_ctrl.h"

typedef decltype(sizeof(0)) size_type;

// Placement new. The freestanding image has no <new>.
inline void *operator new(size_type, void *place) noexcept
{
  return place;
}

namespace {

alignas(airspeed_ctrl) unsigned char model_storage[sizeof(airspeed_ctrl)];
airspeed_ctrl *model = nullptr;

}  // namespace

extern "C" void model_initialize(void)
{
  model = new (model_storage) airspeed_ctrl();
  airspeed_integ_ic_N = 0.0;
  model->initialize();
}

extern "C" void model_step(const struct model_input *input, struct model_output *output)
{
  airspeed_ctrl::ExtU_airspeed_ctrl_T inputs{};
  inputs.V_tas_cmd_m_s = input->v_tas_cmd_m_s;
  inputs.V_tas_m_s = input->v_tas_m_s;
  inputs.h_agl_m = input->h_agl_m;
  inputs.mass_kg = input->mass_kg;
  model->setExternalInputs(&inputs);
  model->step();
  const airspeed_ctrl::ExtY_airspeed_ctrl_T &outputs = model->getExternalOutputs();
  output->thrust_frac = outputs.thrust_frac;
  output->v_err_m_s = outputs.V_err_m_s;
  output->integrator_n = outputs.integrator_N;
}

// A write through a pointer that holds the reset vector of the board. No task region contains it.
extern "C" void model_defect_wild_write(void)
{
  volatile unsigned int *wild = reinterpret_cast<volatile unsigned int *>(0x4u);
  *wild = 0xdeadbeefu;
}

// A loop that does not end. The volatile counter keeps the compiler from removing it.
extern "C" void model_defect_endless_loop(void)
{
  volatile unsigned int counter = 0;
  for (;;) {
    counter = counter + 1u;
  }
}
