#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <pthread.h>
#include <stdint.h>

struct region {
    mach_vm_address_t base;
    mach_vm_size_t bytes;
    vm_prot_t protection;
};

static int observe(mach_vm_address_t address, struct region *region) {
    region->base = address;
    region->bytes = 0;
    vm_region_basic_info_data_64_t info = {0};
    mach_msg_type_number_t count = VM_REGION_BASIC_INFO_COUNT_64;
    mach_port_t object = MACH_PORT_NULL;
    kern_return_t result = mach_vm_region(mach_task_self(), &region->base,
        &region->bytes, VM_REGION_BASIC_INFO_64, (vm_region_info_t)&info,
        &count, &object);
    if (MACH_PORT_VALID(object) &&
        mach_port_deallocate(mach_task_self(), object) != KERN_SUCCESS) {
        return 1;
    }
    if (result != KERN_SUCCESS || count != VM_REGION_BASIC_INFO_COUNT_64 ||
        region->base > address || address - region->base >= region->bytes) {
        return 1;
    }
    region->protection = info.protection;
    return 0;
}

int conduit_macos_stack_observation(size_t *stack, size_t *guard) {
    const mach_vm_address_t top = (uintptr_t)pthread_get_stackaddr_np(pthread_self());
    const size_t reported = pthread_get_stacksize_np(pthread_self());
    if (reported == 0 || top <= reported) {
        return 1;
    }
    const mach_vm_address_t low = top - reported;
    struct region backing;
    struct region protection;
    if (observe(low, &backing) || observe(low - 1, &protection) ||
        backing.base != low || backing.bytes < reported ||
        backing.protection != (VM_PROT_READ | VM_PROT_WRITE) ||
        protection.protection != VM_PROT_NONE ||
        protection.bytes != low - protection.base) {
        return 1;
    }
    // Charge the entire enclosing writable region, including bookkeeping
    // above the pthread-reported stack boundary, and the exact guard.
    *stack = backing.bytes;
    *guard = protection.bytes;
    return 0;
}
